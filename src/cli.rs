//! The command line of `arc`: every command, flag and argument, and the
//! name that the usage event carries for each command.

use crate::api::{KeyScope, OrderId, OrderStatus, Period};
use crate::launch;
use crate::models::filter;
use crate::options;
use clap::builder::styling::RgbColor;
use clap::builder::{PossibleValue, PossibleValuesParser};
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};

#[derive(Parser)]
#[command(name = "arc", version, about, long_about = None)]
#[command(
    after_help = "Run `arc` with no command for the interactive menu: full screen by default, `arc --classic` for the plain list.\n\
Any tool from `arc tools` is also a command: `arc goose`, `arc pi`, `arc omp`.\n\
Worktrees: `--worktree` runs a tool in its own git worktree; `arc worktree` lists them.\n\
Project settings: `arc init` saves the settings to `.arc/config.toml`; `arc doctor` shows what is in use.\n\
Examples:\n  arc login\n  arc model\n  arc model apply 'https://…/models?tab=text&min_context=128k'\n  arc config rank economy\n  arc keys create ci --save\n  arc workspace balance\n  arc workspace usage --days 30\n  arc job\n  arc claude opus/auto\n  arc codex --cap 0.50 exec \"say ready\"\n  arc exec -- python app.py"
)]
pub struct Cli {
    /// Open the full-screen menu. `arc config ui tui` makes it the default.
    #[arg(long, conflicts_with = "classic")]
    pub tui: bool,
    /// Open the plain list menu. `arc config ui classic` makes it the default.
    #[arg(long)]
    pub classic: bool,
    /// Act in a saved workspace for this command only. `arc workspace use` changes it for good.
    #[arg(
        long,
        short = 'w',
        global = true,
        env = "INFERENCE_WORKSPACE",
        value_name = "WORKSPACE"
    )]
    pub workspace: Option<String>,
    /// Read and write the settings of the project in `.arc/config.toml`, and make it in this folder if there is none
    #[arg(long, global = true, conflicts_with = "global")]
    pub local: bool,
    /// Ignore the `.arc` folder of the project and use the global settings
    #[arg(long, global = true)]
    pub global: bool,
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// The commands that start a coding agent. Help lists them apart from the
/// other commands, each name in the color of its brand where it has one.
const INTEGRATIONS: [(&str, Option<RgbColor>); 3] = [
    ("claude", Some(RgbColor(0xd9, 0x77, 0x57))),
    ("codex", Some(RgbColor(0x4c, 0x8d, 0xf6))),
    ("opencode", None),
];

impl Cli {
    pub fn parse_with_help() -> Self {
        let matches = Self::command_with_help().get_matches();
        Self::from_arg_matches(&matches).unwrap_or_else(|e| e.exit())
    }

    /// Clap lists every subcommand under one heading, so the template writes
    /// the two lists itself. Clap removes the colors when the output is not a
    /// terminal or `NO_COLOR` is set.
    fn command_with_help() -> clap::Command {
        let mut cmd = Self::command();
        cmd.build();
        let styles = cmd.get_styles();
        let (header, literal) = (*styles.get_header(), *styles.get_literal());
        let mut commands: Vec<(&str, String)> = vec![];
        let mut integrations: Vec<(&str, String)> = vec![];
        for sub in cmd.get_subcommands().filter(|sub| !sub.is_hide_set()) {
            let about = sub
                .get_about()
                .map(|about| about.to_string())
                .unwrap_or_default();
            match INTEGRATIONS
                .iter()
                .find(|(name, _)| *name == sub.get_name())
            {
                Some(_) => integrations.push((sub.get_name(), about)),
                None => commands.push((sub.get_name(), about)),
            }
        }
        commands.sort();
        integrations.sort();
        let width = commands
            .iter()
            .chain(&integrations)
            .map(|(name, _)| name.len())
            .max()
            .unwrap_or(0);
        let list = |entries: &[(&str, String)]| -> String {
            let mut text = String::new();
            for (name, about) in entries {
                let color = INTEGRATIONS
                    .iter()
                    .find(|(integration, _)| integration == name)
                    .and_then(|(_, color)| *color);
                let style = literal.fg_color(color.map(Into::into).or(literal.get_fg_color()));
                let pad = " ".repeat(width - name.len());
                text.push_str(&format!("  {style}{name}{style:#}{pad}  {about}\n"));
            }
            text
        };
        let template = format!(
            "{{about-with-newline}}\n{{usage-heading}} {{usage}}\n\n\
             {header}Commands:{header:#}\n{}\n\
             {header}Integrations:{header:#}\n{}\n\
             {header}Options:{header:#}\n{{options}}{{after-help}}",
            list(&commands),
            list(&integrations),
        );
        cmd.help_template(template)
            .mut_subcommand("model", |model| {
                model.mut_subcommand("apply", |apply| {
                    let examples = apply
                        .get_after_help()
                        .map(|text| format!("{text}\n\n"))
                        .unwrap_or_default();
                    apply.after_help(format!("{examples}{}", filter::help()))
                })
            })
            .mut_subcommand("config", |config| {
                let examples = config
                    .get_after_help()
                    .map(|text| format!("{text}\n\n"))
                    .unwrap_or_default();
                config.after_help(format!("{examples}{}", options::help()))
            })
    }
}

/// The ids and the aliases of the tools in the connect guide. The parser returns the id.
fn tool_parser() -> PossibleValuesParser {
    PossibleValuesParser::new(
        crate::harness::all()
            .iter()
            .map(|tool| PossibleValue::new(tool.id).aliases(tool.aliases.iter().copied())),
    )
}

#[derive(Subcommand)]
pub enum Command {
    /// Sign in with the browser. The first sign-in also makes an API key for this computer.
    Login {
        /// Save an API key instead of signing in with the browser. Without a value, the command asks for it with hidden input.
        #[arg(long, conflicts_with_all = ["browser", "write", "keys", "projects", "no_open", "account_url"])]
        key: Option<Option<String>>,
        /// Use another exchange, such as a local stack
        #[arg(long)]
        base_url: Option<String>,
        /// Sign in with the browser. This is the default.
        #[arg(long)]
        browser: bool,
        /// Also let the token change guardrails. You must be an owner or admin.
        #[arg(long)]
        write: bool,
        /// Also let the token list, create and revoke API keys. The default lifetime is 1 day.
        #[arg(long)]
        keys: bool,
        /// Also let the token list and make projects, and upload prompts with consent
        #[arg(long)]
        projects: bool,
        /// Print the address and do not open it
        #[arg(long)]
        no_open: bool,
        /// The account gateway, if it is not at `gateway.<domain>`
        #[arg(long)]
        account_url: Option<String>,
    },
    /// Remove the saved keys and tokens, or those of one workspace
    Logout {
        /// Sign out of this workspace only
        workspace: Option<String>,
    },
    /// Show the workspace that commands act in now
    Whoami {
        #[arg(long)]
        json: bool,
    },
    /// List, create and revoke API keys (needs `arc login --keys`)
    Keys {
        #[command(subcommand)]
        command: KeysCommand,
    },
    /// Show the balance and usage of the workspace (needs `arc login`)
    Workspace {
        #[command(subcommand)]
        command: WorkspaceCommand,
    },
    /// Pick a settled job from a list and read its details (needs `arc login`)
    #[command(alias = "jobs")]
    Job {
        /// Show this job and skip the list
        job_id: Option<String>,
        /// UTC days to list, today among them. The exchange allows 1 to 90.
        #[arg(long, default_value_t = crate::commands::DEFAULT_JOB_DAYS, value_parser = clap::value_parser!(u32).range(1..=90))]
        days: u32,
        /// Jobs to load at a time
        #[arg(long, default_value_t = 25, value_parser = clap::value_parser!(u32).range(1..=200))]
        limit: u32,
        #[arg(long)]
        json: bool,
    },
    /// Place, list and cancel resting orders: requests that wait for a price
    #[command(
        alias = "orders",
        args_conflicts_with_subcommands = true,
        after_help = "Examples:\n  arc order place 'Summarize this contract.' --cap 0.02 --model gpt-oss-120b --expires 6h\n  arc order place @notes.txt --cap 0.05\n  arc order --status resting\n  arc order ord_1a2b3c\n  arc order cancel ord_1a2b3c\n\nThe exchange holds the cap from the balance until the order ends."
    )]
    Order(OrderArgs),
    /// List and pick models, open the models page, narrow the list coding agents see
    #[command(alias = "use", args_conflicts_with_subcommands = true)]
    Model(ModelArgs),
    /// List the collections of models that you can call by one name, such as `collection:deepseek`
    #[command(
        args_conflicts_with_subcommands = true,
        after_help = "Examples:\n  arc collections\n  arc collections qwen\n  arc collections --group family\n  arc collections show deepseek\n  arc model collection:deepseek     (save it as the default model)"
    )]
    Collections(CollectionsArgs),
    /// List the saved presets of the workspace, and the name to send for each (needs `arc login`)
    #[command(args_conflicts_with_subcommands = true)]
    Presets(PresetsArgs),
    /// Settings for coding agents: ranking, reasoning effort, first-token limit, context window
    #[command(
        after_help = "Without a terminal, `arc config` prints every setting.\nExamples:\n  arc config                    (choose from a menu)\n  arc config rank economy\n  arc config effort high\n  arc config ttft 2000\n  arc config context 1m\n  arc config effort off"
    )]
    Config {
        /// A setting. Omit to see them all.
        #[arg(value_parser = PossibleValuesParser::new(options::KEYS))]
        key: Option<String>,
        /// The new value. `off` removes the setting. Omit to show the current value.
        value: Option<String>,
        /// Print every setting with the file it comes from, project or global
        #[arg(long, conflicts_with_all = ["key", "value"])]
        sources: bool,
    },
    /// Set the most one request may cost: `arc cap 0.50`, or `arc cap off`
    Cap { value: Option<String> },
    /// Show, turn on or turn off zero data retention: `arc zdr`, `arc zdr off`
    Zdr {
        #[arg(value_parser = ["on", "off"])]
        value: Option<String>,
    },
    /// Save the settings that apply now to `.arc/config.toml` in this folder, for this project
    #[command(
        after_help = "The file holds the primary, subagent and auto mode models, ranking, effort, cap, filter, first-token limit, rules, context window and model aliases. \
It never holds a key or a token, so you can commit it. Inside the project, `arc` reads it over the global settings, \
and a setting that you change there is saved to it. `--global` ignores it for one command.\n\
Examples:\n  arc init\n  arc config rank economy      (saved to the project file once it exists)\n  arc --global config rank fastest"
    )]
    Init {
        /// Replace the file if it exists
        #[arg(long)]
        force: bool,
        /// Print the file and do not write it
        #[arg(long, conflicts_with = "force")]
        print: bool,
        /// Check the values in the project file, and write nothing
        #[arg(long, conflicts_with_all = ["force", "print"])]
        check: bool,
    },
    /// Guided setup: sign in, pick the agent, ranking and cap, connect MCP, save the project file
    Setup,
    /// Show the settings in use here, where they come from, and what is wrong with them
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// Allow the setup command of this project's `.arc/config.toml` (`--revoke` takes it back)
    Trust {
        #[arg(long)]
        revoke: bool,
    },
    /// List and remove the worktrees that `--worktree` made
    #[command(args_conflicts_with_subcommands = true)]
    Worktree {
        /// Print the list as JSON
        #[arg(long)]
        json: bool,
        #[command(subcommand)]
        command: Option<WorktreeCommand>,
    },
    /// Link this folder to a project of the exchange, so each tool run here counts toward it
    Project {
        #[command(subcommand)]
        command: ProjectCommand,
    },
    /// Record the prompts of a project on this computer, review them, and delete them
    #[command(
        args_conflicts_with_subcommands = true,
        after_help = "Examples:\n  arc project link corelight\n  arc record --prompts        (read the notice, then turn recording on)\n  arc claude                  (queues your prompts while it runs)\n  arc record status\n  arc record review\n  arc record publish          (share this folder's settings on the project page)\n  arc record forget"
    )]
    Record {
        #[command(subcommand)]
        command: Option<RecordCommand>,
        /// The address of the project. The default is the project of this folder.
        slug: Option<String>,
        /// Turn recording on for the project. It shows a notice and asks you to type yes.
        #[arg(long)]
        prompts: bool,
    },
    /// Start Claude Code against the exchange
    #[command(
        after_help = "The first argument can set the model for the main agent and the model for subagents, as `main/sub`. \
Aliases: opus, fable, sonnet, haiku, kimi, glm, argon, astra, qwen, auto. You can also use a model id on either side of the `/`.\n\
With no models, `--model` runs everything. Else the main model comes from the session that you resume, `--settings`, or your saved model (`arc model` or a /model choice; a project file comes first). `arc claude` ignores the model settings that a plain `claude` reads, such as ANTHROPIC_MODEL and `.claude/settings.json`. The saved subagent model (`arc model --subagent`) runs the rest. With no saved models, it uses `opus/auto`. A main model with no `/sub` also takes the saved subagent model.\n\
The `auto` alias is the Auto Router model. It does not turn on the auto mode of Claude Code: add `--permission-mode auto` for that. `arc model --auto-mode <model>` sets the model that checks each action in auto mode.\n\
Other arguments go to Claude Code unchanged. Run `claude --help` for its flags.\n\
Examples:\n  arc claude opus/auto\n  arc claude opus           (opus, and the saved subagent model or auto)\n  arc claude fable/auto\n  arc claude opus/opus\n  arc claude glm/glm\n  arc claude opus/auto -p \"explain this repository\"\n  arc claude opus/auto --permission-mode auto\n  arc claude --worktree opus/auto        (in a new git worktree)\n  arc claude opus --worktree=fix --base main"
    )]
    Claude(HarnessArgs),
    /// Start Codex against the exchange
    Codex(HarnessArgs),
    /// Start OpenCode against the exchange
    #[command(
        after_help = "The first argument can set the model for the main agent and the model for subagents and small calls, as `main/sub`. \
One model alone runs everything, unless you saved a subagent model with `arc model --subagent`. Aliases: opus, fable, sonnet, haiku, kimi, glm, argon, astra, qwen, auto. You can also use a model id on either side of the `/`.\n\
If a folder with that name exists, OpenCode opens it as the project instead.\n\
Other arguments go to OpenCode unchanged. Run `opencode --help` for its flags.\n\
Examples:\n  arc opencode kimi\n  arc opencode kimi/auto\n  arc opencode kimi run \"say ready\""
    )]
    Opencode(HarnessArgs),
    /// Start any terminal tool by id: goose, pi, omp, cline, hermes, openhands …
    #[command(
        after_help = "Examples:\n  arc run omp\n  arc run omp --worktree=try-parser --base main\n  arc omp --worktree"
    )]
    Run {
        /// An id from `arc tools`
        #[arg(value_parser = tool_parser(), ignore_case = true)]
        tool: String,
        #[command(flatten)]
        args: HarnessArgs,
    },
    /// List every tool in the connect guide and how to use it
    Tools {
        #[arg(long)]
        json: bool,
    },
    /// Connect an agent to the MCP server of the exchange: `arc mcp claude`
    #[command(
        after_help = "Examples:\n  arc mcp claude     connect Claude Code\n  arc mcp codex      connect Codex\n  arc mcp cursor     connect Cursor\n  arc mcp opencode   connect OpenCode\n  arc mcp            show which agents are connected\n  arc mcp remove claude"
    )]
    Mcp {
        #[command(subcommand)]
        command: Option<McpCommand>,
    },
    /// Set up a desktop app to buy from the exchange: `arc desktop codex`
    #[command(
        after_help = "Examples:\n  arc desktop codex        the Codex app, its IDE extension and CLI\n  arc desktop conductor    Claude Code chats in Conductor\n  arc desktop claude       the Code tab of Claude Desktop\n  arc desktop opencode     the OpenCode app and CLI\n  arc desktop zed          the Claude Agent of Zed\n  arc desktop herdr        the agent menu of Herdr\n  arc desktop              show which apps are set up\n  arc desktop remove codex"
    )]
    Desktop {
        #[command(subcommand)]
        command: Option<DesktopCommand>,
    },
    /// Show the setup for a tool: install, settings to paste, code to copy
    Connect {
        /// An id from `arc tools`. Omit to pick from a list.
        #[arg(value_parser = tool_parser(), ignore_case = true)]
        tool: Option<String>,
        #[arg(short, long)]
        model: Option<String>,
        #[arg(long)]
        cap: Option<f64>,
        /// Filters on the model list, such as `cost_tier=low`. The default is `arc model apply`.
        #[arg(long)]
        filter: Vec<String>,
    },
    /// Send one request to the exchange with the key and the origin added: `arc api GET /v1/models`
    #[command(
        after_help = "Examples:\n  arc api GET /v1/models\n  arc api POST /v1/chat/completions -d '{\"model\":\"architect.auto\",\"messages\":[{\"role\":\"user\",\"content\":\"hi\"}]}'\n  arc api POST /v1/audio/transcriptions -F file=@clip.wav -F model=whisper-large-v3\n\nThe reply goes to stdout as the exchange sends it. A reply that is not 2xx exits with 1 and prints the status to stderr."
    )]
    Api {
        /// GET, POST, PUT, PATCH or DELETE
        method: String,
        /// A path on the exchange, such as /v1/models. The host is always the exchange.
        path: String,
        /// The body. `@file` reads a file and `@-` reads stdin. JSON unless -H sets Content-Type.
        #[arg(short = 'd', long)]
        data: Option<String>,
        /// A multipart field, `name=value` or `name=@file`, as `curl -F`
        #[arg(short = 'F', long = "form")]
        form: Vec<String>,
        /// A header, `Name: value`
        #[arg(short = 'H', long = "header")]
        header: Vec<String>,
        /// The most this request may cost, in USD. The default is the saved cap.
        #[arg(long)]
        cap: Option<f64>,
    },
    /// Run any program with the exchange in its environment (OPENAI_BASE_URL, ANTHROPIC_BASE_URL, keys)
    Exec {
        #[arg(short, long)]
        model: Option<String>,
        #[arg(long)]
        cap: Option<f64>,
        /// The command to run, after `--`
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        command: Vec<String>,
    },
    /// Turn the anonymous usage events on or off, or show what is sent
    Telemetry {
        #[arg(value_enum)]
        action: Option<TelemetryAction>,
    },
    /// Replace arc with the newest version
    #[command(
        after_help = "Other commands check for a newer version once a day. INFERENCE_NO_UPDATE_CHECK=1 turns off the check."
    )]
    Update,
    /// `arc <tool>` for any other tool in the guide
    #[command(external_subcommand)]
    External(Vec<String>),
}

#[derive(Args)]
pub struct ModelArgs {
    #[command(subcommand)]
    pub command: Option<ModelCommand>,
    /// Save this model, router model or preset as the default: `architect/auto`, `gpt-oss-120b`.
    /// Add `:premium`, `:balanced`, `:economy`, `:smartest`, `:fastest` or `:cheapest` to
    /// choose the ranking: `architect/auto:economy`. Add `+web` to search the web for each
    /// message (beta, adds a small fee): `architect/auto:smartest+web`. Omit to list the models
    /// and pick one. `off` removes the default.
    pub name: Option<String>,
    /// Save the model for the subagents and background calls of Claude Code and OpenCode. `off` removes it.
    #[arg(long, value_name = "MODEL")]
    pub subagent: Option<String>,
    /// Save the model that checks each action in Claude Code's auto mode. It must pass your guardrails, or auto mode denies each action it checks. `off` removes it.
    #[arg(long, value_name = "MODEL")]
    pub auto_mode: Option<String>,
    /// List the models that pass these filters, such as `cost_tier=low`. The default is the saved filter.
    #[arg(long)]
    pub filter: Vec<String>,
    /// Print the list as JSON
    #[arg(long)]
    pub json: bool,
    /// Print a table, and do not ask for a choice
    #[arg(long)]
    pub list: bool,
}

#[derive(Args)]
pub struct OrderArgs {
    #[command(subcommand)]
    pub command: Option<OrderCommand>,
    /// Show this order and skip the list
    pub order_id: Option<OrderId>,
    /// List only the orders in this state
    #[arg(long, value_enum)]
    pub status: Option<OrderStatus>,
    /// Orders to load at a time
    #[arg(long, default_value_t = 25, value_parser = clap::value_parser!(u32).range(1..=100))]
    pub limit: u32,
    #[arg(long)]
    pub json: bool,
}

#[derive(Subcommand)]
pub enum OrderCommand {
    /// Place an order. The exchange runs it when an offer's firm cap is at or below the cap.
    Place {
        /// The prompt. `@file` reads a file and `@-` reads stdin.
        prompt: String,
        /// The model. The default is `arc model`.
        #[arg(short, long)]
        model: Option<String>,
        /// The most the order may cost, in USD. The exchange holds it until the order ends.
        #[arg(long)]
        cap: f64,
        /// The most output tokens. A smaller value makes the firm cap of each offer smaller.
        #[arg(long, default_value_t = crate::commands::DEFAULT_ORDER_MAX_TOKENS)]
        max_tokens: u32,
        /// How long the order may rest: 90, 30m, 6h or 1d. The default and the maximum are set by the exchange.
        #[arg(long, value_parser = crate::commands::parse_expiry)]
        expires: Option<u64>,
        /// Send the same key again to get the same order and not a second one. The default is a new key.
        #[arg(long)]
        idempotency_key: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Cancel a resting order. Its cap returns to the balance.
    Cancel {
        order_id: OrderId,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
pub struct CollectionsArgs {
    #[command(subcommand)]
    pub command: Option<CollectionsCommand>,
    /// Words to look for in the name, the description and the models
    pub search: Option<String>,
    /// List one group only
    #[arg(long, value_parser = PossibleValuesParser::new(["family", "job", "list"]))]
    pub group: Option<String>,
    /// Print the list as JSON
    #[arg(long)]
    pub json: bool,
}

#[derive(Subcommand)]
pub enum CollectionsCommand {
    /// Show what a collection holds and how a call to it is bought
    Show {
        /// A collection name, with or without the `collection:` prefix
        name: String,
        /// Print the collection as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
pub struct PresetsArgs {
    #[command(subcommand)]
    pub command: Option<PresetsCommand>,
    /// Print the list as JSON
    #[arg(long)]
    pub json: bool,
}

#[derive(Subcommand)]
pub enum PresetsCommand {
    /// Show the models behind one preset
    Show {
        /// A preset name, with or without the `preset:` prefix
        name: String,
        /// Print the preset as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub enum ModelCommand {
    /// Open the models page in the browser, with the saved filter
    Open {
        /// A word to search for
        search: Option<String>,
        /// Print the address and do not open it
        #[arg(long)]
        no_open: bool,
    },
    /// Save a short name for a model, list the aliases, or remove one
    #[command(
        after_help = "Examples:\n  arc model alias                  (list the aliases)\n  arc model alias list             (the same)\n  arc model alias fast haiku       (save `fast` for claude-haiku-5-5)\n  arc model alias deep qwen3.8-max\n  arc model alias fast             (show one alias)\n  arc model alias fast off         (remove it)\nThen use it like a built-in alias: `arc claude fast/auto`, `arc model fast`."
    )]
    Alias {
        /// The new short name, or `list`. Omit to list every alias.
        name: Option<String>,
        /// A model id or a built-in alias. `off` removes the alias. Omit to show the alias.
        model: Option<String>,
    },
    /// Narrow the model list that coding agents read, from a link to the models page or `key=value` pairs
    #[command(
        after_help = "Examples:\n  arc model apply 'https://app.example.com/models?tab=text&provider=acme&min_context=128k'\n  arc model apply cost_tier=low provider=acme\n  arc model apply off\n  arc model apply            (choose the filters one at a time)"
    )]
    Apply {
        /// A link, a query string or `key=value` pairs. `off` removes the filter.
        /// Omit to choose in a wizard, or to show the saved filter when there is no terminal.
        parts: Vec<String>,
    },
}

#[derive(Subcommand)]
pub enum ProjectCommand {
    /// Set this folder up for a project in one run: workspace, project, API key for it, recording and `.arc/config.toml`
    #[command(
        after_help = "Examples:\n  arc project init                       (ask each question)\n  arc project init \"Inference Hub\"       (name the new project)\n  arc project init inference-hub --existing\n\nThe config holds no secret. Commit it, and run `arc project init` in a clone to finish the setup there."
    )]
    Init {
        /// The name of a new project, or its address with `--existing`
        name: Option<String>,
        /// The project already exists: take its address
        #[arg(long, requires = "name")]
        existing: bool,
        /// Print the sign-in address and do not open the browser. The browser opens only when you must sign in.
        #[arg(long)]
        no_open: bool,
    },
    /// Link this folder to a project. The link is saved in `.arc/config.toml`.
    Link {
        /// The address of the project, as the console shows it
        slug: String,
        /// The cost tag of the project, when it is not the address
        #[arg(long)]
        tag: Option<String>,
    },
    /// Remove the project link of this folder
    Unlink,
    /// Show the project that this folder is linked to
    Show {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub enum RecordCommand {
    /// Show whether recording is on and how many prompts wait
    Status {
        slug: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Decide about each recorded prompt: keep it, drop it, redact it or mark it public
    Review {
        slug: Option<String>,
        /// Print the prompts and decide nothing
        #[arg(long)]
        list: bool,
    },
    /// Publish the settings of this folder on the project page, after you read them and type yes
    Publish {
        slug: Option<String>,
        /// Remove the published settings from the page
        #[arg(long)]
        clear: bool,
    },
    /// Stop recording. The queued prompts stay.
    Off { slug: Option<String> },
    /// Stop recording and delete the queued prompts of this computer
    Forget {
        slug: Option<String>,
        /// Delete without asking
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum TelemetryAction {
    On,
    Off,
    Status,
}

impl Command {
    /// The name and tool that the usage event carries. The names are a fixed
    /// list that the exchange accepts. A tool is
    /// named only when it is in the connect guide, so text that a person types
    /// never leaves the machine.
    pub fn telemetry(&self) -> (&'static str, Option<&'static str>) {
        let tool = |name: &str| launch::find_tool(name).ok().map(|t| t.id);
        match self {
            Self::Login { key: Some(_), .. } => ("login.key", None),
            Self::Login { .. } => ("login.browser", None),
            Self::Logout { .. } => ("logout", None),
            Self::Whoami { .. } => ("whoami", None),
            Self::Record { command, .. } => match command {
                None => ("record.status", None),
                Some(RecordCommand::Status { .. }) => ("record.status", None),
                Some(RecordCommand::Review { .. }) => ("record.review", None),
                Some(RecordCommand::Publish { .. }) => ("record.publish", None),
                Some(RecordCommand::Off { .. }) => ("record.off", None),
                Some(RecordCommand::Forget { .. }) => ("record.forget", None),
            },
            Self::Project { command } => match command {
                ProjectCommand::Init { .. } => ("project.init", None),
                ProjectCommand::Link { .. } => ("project.link", None),
                ProjectCommand::Unlink => ("project.unlink", None),
                ProjectCommand::Show { .. } => ("project.show", None),
            },
            Self::Keys { command } => match command {
                KeysCommand::List { .. } => ("keys.list", None),
                KeysCommand::Create { .. } => ("keys.create", None),
                KeysCommand::Revoke { .. } => ("keys.revoke", None),
            },
            Self::Workspace { command } => match command {
                WorkspaceCommand::List { .. } => ("workspace.list", None),
                WorkspaceCommand::Use { .. } => ("workspace.use", None),
                WorkspaceCommand::Balance { .. } => ("workspace.balance", None),
                WorkspaceCommand::Usage { .. } => ("workspace.usage", None),
            },
            Self::Job { .. } => ("job", None),
            Self::Order(args) => match args.command {
                None => ("order", None),
                Some(OrderCommand::Place { .. }) => ("order.place", None),
                Some(OrderCommand::Cancel { .. }) => ("order.cancel", None),
            },
            Self::Model(_) => ("model", None),
            Self::Collections(_) => ("collections", None),
            Self::Presets(_) => ("presets", None),
            Self::Config { .. } => ("config", None),
            Self::Cap { .. } => ("cap", None),
            Self::Zdr { .. } => ("zdr", None),
            Self::Init { .. } => ("init", None),
            Self::Setup => ("setup", None),
            Self::Doctor { .. } => ("doctor", None),
            Self::Trust { .. } => ("trust", None),
            Self::Worktree { command, .. } => match command {
                None | Some(WorktreeCommand::List { .. }) => ("worktree.list", None),
                Some(WorktreeCommand::Rm { .. }) => ("worktree.rm", None),
                Some(WorktreeCommand::Prune { .. }) => ("worktree.prune", None),
            },
            Self::Claude(_) => ("claude", tool("claude-code")),
            Self::Codex(_) => ("codex", tool("codex")),
            Self::Opencode(_) => ("opencode", tool("opencode")),
            Self::Run { tool: name, .. } => ("run", tool(name)),
            Self::Mcp { command } => match command {
                Some(McpCommand::Remove { .. }) => ("mcp.remove", None),
                Some(McpCommand::Serve) => ("mcp.serve", None),
                Some(McpCommand::Url) | None => ("mcp.url", None),
                Some(_) => ("mcp.add", None),
            },
            Self::Desktop { command } => match command {
                Some(DesktopCommand::Remove { .. }) => ("desktop.remove", None),
                Some(DesktopCommand::Key) => ("desktop.key", None),
                None => ("desktop.status", None),
                Some(_) => ("desktop.setup", None),
            },
            Self::Tools { .. } => ("tools", None),
            Self::Connect { tool: name, .. } => ("connect", name.as_deref().and_then(tool)),
            Self::Api { .. } => ("api", None),
            Self::Exec { .. } => ("exec", None),
            Self::Telemetry { .. } => ("telemetry", None),
            Self::Update => ("update", None),
            Self::External(words) => ("external", words.first().and_then(|w| tool(w))),
        }
    }
}

#[derive(Subcommand)]
pub enum WorktreeCommand {
    /// List the worktrees, with their branch and state. This is the default.
    List {
        /// Print the list as JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove a worktree and its branch
    Rm {
        name: String,
        /// Discard uncommitted changes and delete a branch that has unmerged commits
        #[arg(long)]
        force: bool,
    },
    /// Remove every worktree that has no changes and no commits of its own
    Prune {
        /// Say which worktrees it would remove, and remove none
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
pub enum McpCommand {
    /// Connect Claude Code. The agent signs in with the browser.
    #[command(alias = "claude-code")]
    Claude(McpSetup),
    /// Connect Codex
    Codex(McpSetup),
    /// Connect Cursor
    Cursor(McpSetup),
    /// Connect OpenCode
    Opencode(McpSetup),
    /// Connect an agent by name. The same as `arc mcp <agent>`.
    #[command(hide = true)]
    Add {
        client: McpClient,
        #[command(flatten)]
        setup: McpSetup,
    },
    /// Remove the exchange from the MCP servers of an agent
    Remove {
        client: McpClient,
        /// Show the change and do not make it
        #[arg(long)]
        print: bool,
    },
    /// The bridge that an agent starts: an MCP server on stdin and stdout that forwards to the exchange with the saved key
    Serve,
    /// Print the address of the MCP server
    Url,
}

#[derive(Args)]
pub struct McpSetup {
    /// Start `arc mcp serve` instead, which uses the saved key. For an agent that cannot sign in.
    #[arg(long)]
    pub stdio: bool,
    /// Show the change and do not make it
    #[arg(long)]
    pub print: bool,
}

impl McpCommand {
    /// The agent to connect and how, for the commands that connect one.
    pub fn setup(&self) -> Option<(McpClient, &McpSetup)> {
        match self {
            Self::Claude(s) => Some((McpClient::ClaudeCode, s)),
            Self::Codex(s) => Some((McpClient::Codex, s)),
            Self::Cursor(s) => Some((McpClient::Cursor, s)),
            Self::Opencode(s) => Some((McpClient::Opencode, s)),
            Self::Add { client, setup } => Some((*client, setup)),
            Self::Remove { .. } | Self::Serve | Self::Url => None,
        }
    }
}

pub use crate::commands::desktop::App as DesktopApp;
pub use crate::commands::mcp::Client as McpClient;

#[derive(Subcommand)]
pub enum DesktopCommand {
    /// The Codex app, the Codex IDE extension and the `codex` CLI
    Codex(DesktopSetup),
    /// The Claude Code chats of Conductor
    Conductor(DesktopSetup),
    /// The Code tab of the Claude desktop app
    #[command(alias = "claude-desktop")]
    Claude(DesktopSetup),
    /// The OpenCode desktop app and the `opencode` CLI
    Opencode(DesktopSetup),
    /// The Claude Agent of Zed's external agents
    Zed(DesktopSetup),
    /// The agent menu of Herdr: one entry for each installed agent
    Herdr(DesktopSetup),
    /// Take the exchange out of the settings of an app
    Remove {
        app: DesktopApp,
        /// Show the change and do not make it
        #[arg(long)]
        print: bool,
    },
    /// Print the saved key. Codex and Claude Desktop run this to get it.
    #[command(hide = true)]
    Key,
}

#[derive(Args)]
pub struct DesktopSetup {
    /// The model. The default is the saved model.
    #[arg(short, long)]
    pub model: Option<String>,
    /// The most to pay for one request, in USD. The default is the saved cap.
    #[arg(long)]
    pub cap: Option<f64>,
    /// Show the change and do not make it
    #[arg(long)]
    pub print: bool,
}

impl DesktopCommand {
    /// The app to set up and how, for the commands that set one up.
    pub fn setup(&self) -> Option<(DesktopApp, &DesktopSetup)> {
        match self {
            Self::Codex(s) => Some((DesktopApp::Codex, s)),
            Self::Conductor(s) => Some((DesktopApp::Conductor, s)),
            Self::Claude(s) => Some((DesktopApp::Claude, s)),
            Self::Opencode(s) => Some((DesktopApp::Opencode, s)),
            Self::Zed(s) => Some((DesktopApp::Zed, s)),
            Self::Herdr(s) => Some((DesktopApp::Herdr, s)),
            Self::Remove { .. } | Self::Key => None,
        }
    }
}

#[derive(Subcommand)]
pub enum WorkspaceCommand {
    /// List the workspaces that this computer is signed in to
    #[command(alias = "ls")]
    List {
        #[arg(long)]
        json: bool,
    },
    /// Switch to a saved workspace. With no name, pick from a list.
    #[command(alias = "switch")]
    Use {
        /// The handle or the name of the workspace, or a part of it
        workspace: Option<String>,
    },
    /// Show what the workspace can spend: available, held, deposited and spent
    Balance {
        #[arg(long)]
        json: bool,
    },
    /// Show what the workspace spent, in total and per model
    Usage {
        /// UTC days to include, today among them. The exchange allows 1 to 90.
        #[arg(long, default_value_t = 7, value_parser = clap::value_parser!(u32).range(1..=90))]
        days: u32,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub enum KeysCommand {
    /// List the keys of the workspace
    List {
        /// Include revoked keys
        #[arg(long)]
        all: bool,
        #[arg(long)]
        json: bool,
    },
    /// Create a key. It is shown once.
    Create {
        /// A name for the key. Omit to be asked.
        name: Option<String>,
        /// What the key may do: `spend` places jobs, `read` reads the account, `list` reads the market
        #[arg(long, value_enum, default_value_t = KeyScope::Spend)]
        scope: KeyScope,
        /// Days until the key expires. Absent means it never expires.
        #[arg(long)]
        expires_days: Option<u32>,
        /// The most the key may spend in USD
        #[arg(long)]
        spend_limit: Option<f64>,
        /// How often the limit resets. Absent means it applies for the life of the key.
        #[arg(long, value_enum, requires = "spend_limit")]
        period: Option<Period>,
        /// Use the key for coding agents (`arc claude` …)
        #[arg(long)]
        save: bool,
        #[arg(long)]
        json: bool,
    },
    /// Revoke a key by its id
    Revoke { key_id: String },
}

#[derive(Args)]
pub struct HarnessArgs {
    /// Model for this run only. The default is `arc model`.
    #[arg(short, long)]
    pub model: Option<String>,
    /// Most one request may cost this run, in USD
    #[arg(long)]
    pub cap: Option<f64>,
    /// Filters on the model list this run, such as `cost_tier=low`. The default is `arc model apply`.
    /// An empty value (`--filter ''`) turns the saved filter off for this run.
    #[arg(long)]
    pub filter: Vec<String>,
    /// Count this run's calls toward a project of the exchange, by its address. The default is the
    /// project that `arc project link` saved for the folder.
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    /// Run the tool in a new git worktree of the current repository, on the branch `arc/<name>`.
    /// Give the name as `--worktree=name`. Put the flag before the model: after the model
    /// the tool gets every argument, including its own `--worktree`.
    /// The worktree goes when the run leaves it unchanged. If a worktree of that name exists, it is used again.
    #[arg(long, value_name = "NAME", num_args = 0..=1, require_equals = true)]
    pub worktree: Option<Option<String>>,
    /// Run the tool in the current folder, though the project settings turn worktrees on
    #[arg(long, conflicts_with = "worktree")]
    pub no_worktree: bool,
    /// Start a new worktree from this branch or commit. The default is HEAD.
    #[arg(long, value_name = "REF")]
    pub base: Option<String>,
    /// Keep the worktree after a run that changed nothing
    #[arg(long)]
    pub keep: bool,
    /// Do not record the prompts of this run, though recording is on for the project
    #[arg(long)]
    pub no_record: bool,
    /// Remove the worktree after a run that changed nothing, though the project settings keep it
    #[arg(long, conflicts_with = "keep")]
    pub no_keep: bool,
    /// Passed to the tool unchanged, so any flag that `arc` does not own works, such as
    /// `arc claude --yolo`. Put `--` first to pass a flag that `arc` owns, such as
    /// `arc claude -- --model sonnet`. Run the tool with `--help` for its flags.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    pub args: Vec<String>,
}

impl HarnessArgs {
    /// The launch that these flags ask for. `--keep` and `--no-keep` give
    /// `Some(true)` and `Some(false)`, and neither flag leaves the setting.
    pub fn request(self, tool: &'static crate::harness::Tool) -> launch::Request {
        launch::Request {
            tool,
            model: self.model,
            cap_usd: self.cap,
            filter: (!self.filter.is_empty()).then_some(self.filter),
            worktree: self.worktree,
            project: self.project,
            no_record: self.no_record,
            no_worktree: self.no_worktree,
            base: self.base,
            keep: self.keep.then_some(true).or(self.no_keep.then_some(false)),
            args: self.args,
        }
    }
}

/// The flags of `arc <tool>` when the tool has no command of its own.
#[derive(Parser)]
pub struct ExternalArgs {
    #[command(flatten)]
    pub args: HarnessArgs,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_is_well_formed() {
        Cli::command().debug_assert();
        Cli::command_with_help().debug_assert();
    }

    #[test]
    fn help_lists_the_commands_and_the_integrations_apart_in_order() {
        let help = Cli::command_with_help().render_help().to_string();
        let section = |heading: &str| -> Vec<String> {
            help.split(heading)
                .nth(1)
                .unwrap()
                .lines()
                .skip(1)
                .take_while(|line| !line.is_empty())
                .map(|line| line.split_whitespace().next().unwrap().to_string())
                .collect()
        };
        let commands = section("Commands:");
        let mut sorted = commands.clone();
        sorted.sort();
        assert_eq!(commands, sorted);
        assert!(commands.contains(&"login".to_string()));
        assert_eq!(section("Integrations:"), ["claude", "codex", "opencode"]);
    }

    fn telemetry_of(argv: &[&str]) -> (&'static str, Option<&'static str>) {
        Cli::try_parse_from(argv)
            .unwrap()
            .command
            .unwrap()
            .telemetry()
    }

    #[test]
    fn a_usage_event_names_the_command_and_a_known_tool_only() {
        assert_eq!(
            telemetry_of(&["arc", "claude"]),
            ("claude", Some("claude-code"))
        );
        assert_eq!(
            telemetry_of(&["arc", "login", "--key", "k"]),
            ("login.key", None)
        );
        assert_eq!(
            telemetry_of(&["arc", "login", "--browser"]),
            ("login.browser", None)
        );
        assert_eq!(
            telemetry_of(&["arc", "keys", "revoke", "id"]),
            ("keys.revoke", None)
        );
        assert_eq!(
            telemetry_of(&["arc", "run", "goose"]),
            ("run", Some("goose"))
        );
        assert_eq!(telemetry_of(&["arc", "goose"]), ("external", Some("goose")));
        assert_eq!(telemetry_of(&["arc", "orders"]), ("order", None));
        assert_eq!(
            telemetry_of(&["arc", "order", "place", "hi", "--cap", "0.02"]),
            ("order.place", None)
        );
        assert_eq!(
            telemetry_of(&["arc", "order", "cancel", "ord_1"]),
            ("order.cancel", None)
        );
    }

    #[test]
    fn text_that_is_not_a_tool_is_not_sent() {
        assert!(Cli::try_parse_from(["arc", "run", "my-secret-project"]).is_err());
        assert_eq!(
            telemetry_of(&["arc", "my-secret-project"]),
            ("external", None)
        );
        assert!(Cli::try_parse_from(["arc", "connect", "nonsense"]).is_err());
        assert_eq!(
            telemetry_of(&["arc", "exec", "--", "python", "app.py"]),
            ("exec", None)
        );
    }

    #[test]
    fn an_order_needs_a_cap_and_reads_its_state_and_expiry() {
        assert!(Cli::try_parse_from(["arc", "order", "place", "hi"]).is_err());
        assert!(
            Cli::try_parse_from([
                "arc",
                "order",
                "place",
                "hi",
                "--cap",
                "0.1",
                "--expires",
                "6h"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "arc",
                "order",
                "place",
                "hi",
                "--cap",
                "0.1",
                "--expires",
                "1w"
            ])
            .is_err()
        );
        assert!(Cli::try_parse_from(["arc", "order", "--status", "in_progress"]).is_ok());
        assert!(Cli::try_parse_from(["arc", "order", "--status", "unknown"]).is_err());
        assert!(Cli::try_parse_from(["arc", "order", "ord_1a2b"]).is_ok());
    }

    #[test]
    fn collections_and_presets_list_and_show() {
        assert!(Cli::try_parse_from(["arc", "collections"]).is_ok());
        assert!(Cli::try_parse_from(["arc", "collections", "qwen", "--json"]).is_ok());
        assert!(Cli::try_parse_from(["arc", "collections", "--group", "family"]).is_ok());
        assert!(Cli::try_parse_from(["arc", "collections", "--group", "other"]).is_err());
        assert!(Cli::try_parse_from(["arc", "collections", "show", "deepseek"]).is_ok());
        assert!(Cli::try_parse_from(["arc", "presets", "--json"]).is_ok());
        assert!(Cli::try_parse_from(["arc", "presets", "show", "fast"]).is_ok());
        assert_eq!(telemetry_of(&["arc", "collections"]), ("collections", None));
        assert_eq!(
            telemetry_of(&["arc", "presets", "show", "x"]),
            ("presets", None)
        );
    }
}
