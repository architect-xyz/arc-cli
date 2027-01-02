//! How to connect a coding agent, SDK or app to the exchange.
//!
//! There is one file for each tool in the connect guide of the exchange
//! (`arc tools` lists them). A file holds two things:
//!
//! - a [`Guide`]: what to install, what to paste and what to run. It never
//!   holds the key. It names the environment variable instead.
//! - for a tool that this crate can start, a [`Plan`]: a program, its
//!   arguments, its environment and the files it needs.
//!
//! A plan for a tool with a terminal client writes no file that belongs to
//! the user. Where a tool can read its settings only from a file, the plan
//! names a file that this crate owns, and that file holds no key.

use crate::models::name::{DEFAULT_AUTO_CAP_USD, is_auto};

pub mod agents;
pub mod apps;
mod clients;
pub mod env;
mod openai;
pub mod recipes;
mod sdks;
mod vector_stores;

/// The header that tells the exchange this request came through the `arc`
/// command, so its receipt reads "Arc CLI > Claude Code". The exchange keeps
/// the value only if it knows it. A plan sends it. A guide does not, because a
/// person who follows a guide runs the tool without the command.
pub const VIA_HEADER: &str = "x-architect-via";
/// The request header that carries purchasing rules as JSON.
pub const RULES_HEADER: &str = "x-architect-rules";

/// The header that labels a call with the cost tag of a project.
pub const TAG_HEADER: &str = "x-architect-tag";

/// The header that says what the exchange can do when an offer does not take
/// the asked reasoning level. See [`Launch::purchase_headers`].
pub const REASONING_FALLBACK_HEADER: &str = "x-architect-reasoning-fallback";
/// The consent that a coding agent gets: another level, or no level.
const ANY_LEVEL: &str = "any";
pub const VIA_VALUE: &str = "arc-cli";

/// The output limit to set when the exchange does not state one for the model.
pub const DEFAULT_OUTPUT_TOKENS: u64 = 16_384;

/// The name of the environment variable that holds the key for tools that
/// read it by name.
pub const KEY_VAR: &str = "ARCHITECT_API_KEY";

/// The names before the rename. A tool that an older `arc` set up, and a plugin
/// that is pinned to its release, read these, so a run still sets them.
pub const LEGACY_KEY_VAR: &str = "LIQUID_API_KEY";

/// The name of the environment variable that holds the origin of the exchange.
/// Every plan sets it next to the key, so an agent that reads the key also
/// reads where the key works. Without it, an agent that needs the REST API
/// guesses a host, and a guess sends the key to a stranger. `arc` reads the
/// same variable, so `arc api` inside a run goes to the same exchange.
pub const BASE_URL_VAR: &str = "ARCHITECT_BASE_URL";

/// See [`LEGACY_KEY_VAR`].
pub const LEGACY_BASE_URL_VAR: &str = "LIQUID_BASE_URL";

/// The path of the instruction file for OpenCode, under the home directory.
pub const OPENCODE_INSTRUCTIONS_PATH: &str = ".config/arc/opencode/AGENTS.md";

/// The rules that an agent reads about the key in its environment. The key of
/// a run works at one origin, and an agent that sends it anywhere else leaks
/// it. The text names `arc api` as the way to call the exchange from a
/// shell, so the agent has no reason to read the key at all. With `base_url`,
/// the text names the origin; without it, the text points at [`BASE_URL_VAR`],
/// for a file whose content must not change between runs.
pub fn agent_instructions(base_url: Option<&str>) -> String {
    let origin = match base_url {
        Some(base_url) => {
            format!("`{base_url}` (also in the `{BASE_URL_VAR}` environment variable)")
        }
        None => format!("the origin in the `{BASE_URL_VAR}` environment variable"),
    };
    let chat = r#"'{"model":"architect.auto","messages":[{"role":"user","content":"hi"}]}'"#;
    format!(
        "# Architect Inference\n\n\
         The model of this session is bought from Architect Inference, an exchange at {origin}. \
         The `{KEY_VAR}` environment variable holds a key of the exchange, issued for this session alone. \
         The key works only at that origin. Never send it to any other host, and never guess a host for it: \
         a host that answers 401 is not the exchange.\n\n\
         To call the exchange from a shell or a script, run `arc api <METHOD> <path>`, which adds the key \
         and the origin itself. Examples: `arc api GET /v1/models`, \
         `arc api POST /v1/audio/transcriptions -F file=@clip.wav -F model=whisper-large-v3`, \
         `arc api POST /v1/chat/completions -d {chat}`. \
         An OpenAI client takes the origin with `/v1` as its base URL and the key as its API key.\n"
    )
}

/// How a person uses a tool with the exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A terminal program. [`Tool::plan`] starts it with nothing else to set
    /// up.
    Launch,
    /// A terminal program that must be set up once with the [`Guide`] before
    /// [`Tool::plan`] starts it. The plan cannot check that the setup is
    /// done.
    LaunchAfterSetup,
    /// An editor or app with its own settings screen. Only the [`Guide`]
    /// applies: values to paste.
    App,
    /// A library or `curl`. Run your own program with [`library_env`].
    Library,
}

impl Kind {
    /// Whether [`Tool::plan`] can start this kind of tool.
    pub fn is_startable(self) -> bool {
        matches!(self, Self::Launch | Self::LaunchAfterSetup)
    }
}

/// The API format a tool speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    OpenAi,
    Anthropic,
}

/// What a tool does with the settings of a launch. Each harness states its
/// own, so a caller reads a fact and never matches on a tool id.
#[derive(Debug, Clone, Copy)]
pub struct Caps {
    /// [`Tool::plan`] applies the model filter when the tool starts. Only the
    /// tools that read the model list from the exchange on every start do.
    pub model_filter: bool,
    /// [`Tool::plan`] writes the names of [`Launch::catalog`] into the model
    /// list of the tool. These tools list only the models that their own
    /// settings declare, and do not read `/v1/models`. The other tools read
    /// the list themselves or take one model name.
    pub catalog: bool,
    /// [`Tool::plan`] passes the reasoning effort to the tool. Claude Code
    /// chooses its own effort in the request.
    pub effort: bool,
    /// The arguments that make the tool open its most recent session of the
    /// current folder, or `None` for a tool with no such option. Without them,
    /// a tool starts a new session.
    pub resume: Option<&'static [&'static str]>,
}

impl Caps {
    pub const NONE: Self = Self {
        model_filter: false,
        catalog: false,
        effort: false,
        resume: None,
    };

    /// What the Resume row of a menu calls the action: a tool with no resume
    /// option starts a new session, and the row must not say otherwise.
    pub fn resume_verb(&self) -> &'static str {
        if self.resume.is_some() {
            "Resume"
        } else {
            "Start"
        }
    }
}

/// One tool in the connect guide.
pub struct Tool {
    /// The id in the harness registry of the exchange.
    pub id: &'static str,
    pub name: &'static str,
    /// Other names that find this tool, such as its program name.
    pub aliases: &'static [&'static str],
    pub kind: Kind,
    pub dialect: Dialect,
    /// The executable to find on `PATH`, for a tool this crate can start.
    pub program: Option<&'static str>,
    pub caps: Caps,
    plan: Option<fn(&Launch<'_>) -> Plan>,
    guide: fn(&Launch<'_>) -> Guide,
}

impl Tool {
    /// A tool with a settings screen of its own. Only its guide applies.
    pub(crate) const fn app(
        id: &'static str,
        name: &'static str,
        aliases: &'static [&'static str],
        guide: fn(&Launch<'_>) -> Guide,
    ) -> Self {
        Self::guide_only(id, name, aliases, Kind::App, Dialect::OpenAi, guide)
    }

    /// A library or `curl`. Only its guide applies.
    pub(crate) const fn library(
        id: &'static str,
        name: &'static str,
        aliases: &'static [&'static str],
        dialect: Dialect,
        guide: fn(&Launch<'_>) -> Guide,
    ) -> Self {
        Self::guide_only(id, name, aliases, Kind::Library, dialect, guide)
    }

    const fn guide_only(
        id: &'static str,
        name: &'static str,
        aliases: &'static [&'static str],
        kind: Kind,
        dialect: Dialect,
        guide: fn(&Launch<'_>) -> Guide,
    ) -> Self {
        Self {
            id,
            name,
            aliases,
            kind,
            dialect,
            program: None,
            caps: Caps::NONE,
            plan: None,
            guide,
        }
    }

    /// The one command that installs a tool this crate can start, or `None`.
    /// It comes from the recipe of the tool, which the connect guide and the
    /// other setup guides also read.
    pub fn install(&self) -> Option<&'static str> {
        if !self.kind.is_startable() {
            return None;
        }
        recipes::get(self.id)?.cli_install.as_deref()
    }

    /// The plan to start this tool, or `None` for an app or a library.
    pub fn plan(&self, launch: &Launch<'_>) -> Option<Plan> {
        self.plan.map(|plan| plan(launch))
    }

    /// The setup for this tool. It names the key by variable and never holds
    /// it.
    pub fn guide(&self, launch: &Launch<'_>) -> Guide {
        let mut guide = (self.guide)(launch);
        if guide.install.is_none() {
            guide.install = recipes::get(self.id).and_then(|recipe| recipe.install.clone());
        }
        guide
    }

    pub fn matches(&self, name: &str) -> bool {
        let name = name.trim().to_lowercase();
        self.id == name || self.aliases.contains(&name.as_str())
    }
}

impl std::fmt::Debug for Tool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tool").field("id", &self.id).finish()
    }
}

/// Every tool in the connect guide, in the order of the guide.
pub fn all() -> &'static [&'static Tool] {
    static ALL: &[&Tool] = &[
        &agents::claude::TOOL,
        &agents::codex::TOOL,
        &agents::copilot::TOOL,
        &agents::dsh::TOOL,
        &agents::grok_build::TOOL,
        &agents::pi::TOOL,
        &agents::omp::TOOL,
        &apps::reason::TOOL,
        &apps::cursor::TOOL,
        &agents::opencode::TOOL,
        &agents::cline::TOOL,
        &apps::zcode::TOOL,
        &apps::roo::TOOL,
        &agents::goose::TOOL,
        &agents::crush::TOOL,
        &agents::factory_droid::TOOL,
        &agents::freehand::TOOL,
        &agents::qwen_code::TOOL,
        &agents::mistral_vibe::TOOL,
        &agents::kilo::TOOL,
        &agents::kimi_cli::TOOL,
        &agents::aider::TOOL,
        &agents::open_interpreter::TOOL,
        &agents::nanobot::TOOL,
        &agents::codewhale::TOOL,
        &agents::deepagents::TOOL,
        &apps::openwebui::TOOL,
        &apps::cherry::TOOL,
        &apps::rikkahub::TOOL,
        &apps::comfyui::TOOL,
        &apps::n8n::TOOL,
        &openai::sdk::TOOL,
        &sdks::anthropic_sdk::TOOL,
        &agents::claude::agent_sdk::TOOL,
        &openai::agents_sdk::TOOL,
        &agents::openhands::sdk::TOOL,
        &agents::openhands::cli::TOOL,
        &agents::hermes::TOOL,
        &agents::openclaw::TOOL,
        &sdks::vercel_ai::TOOL,
        &sdks::litellm::TOOL,
        &sdks::langchain::TOOL,
        &vector_stores::llamaindex::TOOL,
        &vector_stores::pgvector::TOOL,
        &vector_stores::qdrant::TOOL,
        &vector_stores::pinecone::TOOL,
        &apps::ragflow::TOOL,
        &sdks::mcp::TOOL,
        &sdks::curl::TOOL,
    ];
    ALL
}

/// The flags in `extra` that the plan already sets for the tool. The tool
/// receives both, so the later one may override what `arc` set up for the
/// exchange. A flag that the plan repeats, such as Codex's `-c`, takes many
/// values and is not a clash.
pub fn clashes(plan: &Plan, extra: &[String]) -> Vec<String> {
    let flag = |arg: &str| {
        arg.starts_with('-')
            .then(|| arg.split('=').next().unwrap_or(arg).to_string())
    };
    let set: Vec<String> = plan.args.iter().filter_map(|arg| flag(arg)).collect();
    let mut found = vec![];
    for name in extra.iter().filter_map(|arg| flag(arg)) {
        let once = set.iter().filter(|set| **set == name).count() == 1;
        if once && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// Finds a tool by id or alias, ignoring case.
pub fn find(name: &str) -> Option<&'static Tool> {
    all().iter().copied().find(|tool| tool.matches(name))
}

/// What a tool needs to know to buy from the exchange.
#[derive(Debug, Clone, Default)]
pub struct Launch<'a> {
    /// The exchange origin, with no `/v1`.
    pub base_url: &'a str,
    /// The key. A [`Plan`] carries it in the environment. A [`Guide`] never
    /// does.
    pub api_key: &'a str,
    /// A name for `model`, already normalized.
    pub model: &'a str,
    /// The model for Claude Code subagents and background calls. `None` uses
    /// `model`.
    pub subagent_model: Option<&'a str>,
    /// The model for the classifier of Claude Code's auto mode. `None` leaves
    /// the choice to Claude Code, which then uses the subagent model.
    pub auto_mode_model: Option<&'a str>,
    /// The most one request may cost, in USD. A name that needs a bound gets
    /// [`DEFAULT_AUTO_CAP_USD`] when this is `None`.
    pub cap_usd: Option<f64>,
    /// The filters on the model list, as one query string such as
    /// `cost_tier=low&provider=acme`. See [`crate::models::filter`].
    pub filter: Option<&'a str>,
    /// The slowest first token that a request accepts, in milliseconds, sent
    /// as `x-architect-ttft-ms`.
    pub ttft_ms: Option<u32>,
    /// Purchasing rules as compact JSON, sent as `x-architect-rules`. See
    /// [`crate::options::rules_header`].
    pub rules: Option<&'a str>,
    /// The cost tag of the project that the folder builds, sent as
    /// `x-architect-tag`. See [`crate::record::link`].
    pub tag: Option<&'a str>,
    /// The input window of the model, in tokens. A tool that cannot read it
    /// from the exchange assumes a smaller one, and compacts too early.
    pub context_tokens: Option<u64>,
    /// The most output tokens of one request. The model states it. A tool
    /// that cannot read it from the exchange gets [`DEFAULT_OUTPUT_TOKENS`].
    pub output_tokens: Option<u64>,
    /// How hard the model thinks: `low`, `medium` or `high`. Only a tool that
    /// has a setting for it applies it. See [`Caps::effort`].
    pub effort: Option<&'a str>,
    /// The names that Claude Code must name with a trailing `[1m]`. The router
    /// lists a name whose window holds a million tokens or more that way, and
    /// Claude Code accepts only an id that the list holds. See
    /// [`agents::claude::listed`].
    pub long_context: &'a [String],
    /// The names the tool may offer in its model list. Only a tool that
    /// writes its own list reads it. See [`Caps::catalog`]. When it is
    /// empty, the tool lists `model` alone.
    pub catalog: &'a [crate::models::Card],
    /// The config directory of Claude Code for this start. Only Claude Code
    /// reads it. See [`crate::claude_home`].
    pub claude_home: Option<&'a crate::claude_home::ClaudeHome>,
    /// How Claude Code gets its main model. Only Claude Code reads it.
    pub claude_start: agents::claude::order::Start,
    /// Whether the plan adds the MCP server of the exchange with `api_key`.
    /// Only Claude Code and OpenCode read it. See [`crate::launch`].
    pub add_mcp: bool,
}

impl Launch<'_> {
    /// The chat models for a tool that writes its own model list: the chosen
    /// models first, then each other name of the catalog once. A name that
    /// does not make text or does not accept tool calls is left out, unless
    /// the person chose it. A chosen name with no card is still listed.
    fn listed_models(&self) -> Vec<(&str, Option<&crate::models::Card>)> {
        let card = |id: &str| self.catalog.iter().find(|card| card.id == id);
        let chosen = std::iter::once(self.model).chain(self.subagent_model);
        let others = self
            .catalog
            .iter()
            .filter(|card| card.job_kind.as_deref().is_none_or(|kind| kind == "chat"))
            .filter(|card| card.accepts("tools"))
            .map(|card| card.id.as_str());
        let mut seen = std::collections::HashSet::new();
        chosen
            .chain(others)
            .filter(|id| seen.insert(*id))
            .map(|id| (id, card(id)))
            .collect()
    }

    /// The cap to send as `x-architect-cap-usd`, if any. Every request sends the
    /// same header, so the cap is needed if either model needs it.
    pub fn effective_cap_usd(&self) -> Option<f64> {
        let needs_cap = is_auto(self.model)
            || self.subagent_model.is_some_and(is_auto)
            || self.auto_mode_model.is_some_and(is_auto);
        self.cap_usd
            .or_else(|| needs_cap.then_some(DEFAULT_AUTO_CAP_USD))
    }

    fn cap_header_value(&self) -> Option<String> {
        self.effective_cap_usd().map(cap_text)
    }

    /// The purchasing headers that every coding agent sends: the headers of
    /// [`Self::request_headers`] and the consent for another reasoning level.
    /// An agent sends a level that the person did not choose, so an offer that
    /// does not take it can still win. A saved rule of the person replaces the
    /// consent. An agent adds its own headers to these.
    pub(crate) fn purchase_headers(&self) -> Vec<(&'static str, String)> {
        self.purchase_headers_with(self.cap_header_value())
    }

    /// Like [`Self::purchase_headers`], for a sample that always shows the cap
    /// header: the cap in force, else the default that Auto gets.
    fn purchase_headers_with_default_cap(&self) -> Vec<(&'static str, String)> {
        self.purchase_headers_with(Some(self.cap_or_default()))
    }

    fn purchase_headers_with(&self, cap: Option<String>) -> Vec<(&'static str, String)> {
        let mut headers = self.request_headers_with(cap);
        if self.saved_reasoning_fallback().is_none() {
            headers.push((REASONING_FALLBACK_HEADER, ANY_LEVEL.to_string()));
        }
        headers
    }

    fn saved_reasoning_fallback(&self) -> Option<&'static str> {
        crate::rules::saved_choice(self.rules, "reasoning_fallback")
    }

    /// The consent for a setup that cannot carry [`Self::rules`]: the saved
    /// rule of the person, else any level.
    fn reasoning_fallback(&self) -> &'static str {
        self.saved_reasoning_fallback().unwrap_or(ANY_LEVEL)
    }

    /// The headers of a request that the person writes, such as a `curl`
    /// sample or `arc api`: the cap, the first-token limit, the saved rules
    /// and the cost tag. The person chose its reasoning level, so they hold no
    /// consent for another one.
    pub(crate) fn request_headers(&self) -> Vec<(&'static str, String)> {
        self.request_headers_with(self.cap_header_value())
    }

    fn request_headers_with(&self, cap: Option<String>) -> Vec<(&'static str, String)> {
        cap.map(|cap| ("x-architect-cap-usd", cap))
            .into_iter()
            .chain(
                self.ttft_ms
                    .map(|ms| ("x-architect-ttft-ms", ms.to_string())),
            )
            .chain(self.rules.map(|rules| (RULES_HEADER, rules.to_string())))
            .chain(self.tag.map(|tag| (TAG_HEADER, tag.to_string())))
            .collect()
    }

    /// The cap for a sample that always shows the header: the cap in force,
    /// else the default that Auto gets.
    fn cap_or_default(&self) -> String {
        cap_text(self.effective_cap_usd().unwrap_or(DEFAULT_AUTO_CAP_USD))
    }

    /// The origin with `/v1`: the base URL for OpenAI clients.
    fn v1(&self) -> String {
        format!("{}/v1", self.base_url)
    }

    /// The filters as the end of a model list URL: `?cost_tier=low`, or
    /// nothing. The text is plain, so it needs no encoding.
    fn filter_query(&self) -> String {
        self.filter
            .map(|filter| format!("?{filter}"))
            .unwrap_or_default()
    }

    /// `$ARCHITECT_API_KEY`, for text that a person copies.
    fn key_ref() -> String {
        format!("${KEY_VAR}")
    }
}

/// A cap as the text of the header: two decimals, or more when the cap needs
/// them. Two decimals alone send $0.005 as `0.01`, which is twice the limit.
pub(crate) fn cap_text(cap: f64) -> String {
    let cents = format!("{cap:.2}");
    if cents.parse() == Ok(cap) {
        cents
    } else {
        cap.to_string()
    }
}

/// A process to start.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    pub program: String,
    pub args: Vec<String>,
    pub env: env::Env,
    /// Files to write before the start. They hold no key.
    pub files: Vec<ConfigFile>,
}

impl Plan {
    fn new(program: &str) -> Self {
        Self {
            program: program.to_string(),
            ..Self::default()
        }
    }

    fn env(mut self, name: &str, value: impl Into<String>) -> Self {
        self.env.set(name, value);
        self
    }

    fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    /// Passes the key in the variable that the tool reads by name, and the
    /// origin next to it.
    fn key(self, launch: &Launch<'_>) -> Self {
        self.env(KEY_VAR, launch.api_key)
            .env(BASE_URL_VAR, launch.base_url)
    }
}

/// A file that a plan writes. The tool reads its provider only from a file at
/// a fixed place, and no other file is in that place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFile {
    /// Relative to the home directory.
    pub home_path: String,
    pub contents: String,
}

/// What to show a person who sets a tool up by hand.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Guide {
    /// Commands that install the tool.
    pub install: Option<String>,
    /// Values for a settings screen.
    pub fields: Vec<Field>,
    /// Commands, files and code, each with a label.
    pub snippets: Vec<Snippet>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    pub label: String,
    pub language: &'static str,
    pub code: String,
}

impl Guide {
    fn field(mut self, label: &str, value: impl Into<String>) -> Self {
        self.fields.push(Field {
            label: label.to_string(),
            value: value.into(),
        });
        self
    }

    fn key_field(self) -> Self {
        let key = Launch::key_ref();
        self.field("API key", format!("{key}  (paste your key)"))
    }

    fn snippet(mut self, label: &str, language: &'static str, code: impl Into<String>) -> Self {
        self.snippets.push(Snippet {
            label: label.to_string(),
            language,
            code: code.into(),
        });
        self
    }

    /// Adds the code samples of the recipe of `id`.
    fn recipe_code(mut self, id: &str, launch: &Launch<'_>) -> Self {
        let samples = recipes::get(id)
            .map(|recipe| recipe.code(launch))
            .unwrap_or_default();
        for (label, language, code) in samples {
            self = self.snippet(&label, language, code);
        }
        self
    }

    fn note(mut self, note: &str) -> Self {
        self.notes.push(note.to_string());
        self
    }
}

/// The settings of an editor extension that offers an "OpenAI Compatible"
/// provider.
fn openai_compatible_guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .field("Provider", "OpenAI Compatible")
        .field("Base URL", launch.v1())
        .key_field()
        .field("Model", launch.model)
}

/// The environment for a program that uses an OpenAI or Anthropic client and
/// takes its endpoint from the environment. The official SDKs, LiteLLM and
/// LangChain read these names. A program that sets its own endpoint in code
/// does not need them.
pub fn library_env(launch: &Launch<'_>) -> env::Env {
    let v1 = launch.v1();
    [
        ("OPENAI_BASE_URL", v1.as_str()),
        ("OPENAI_API_BASE", v1.as_str()),
        ("OPENAI_API_KEY", launch.api_key),
        ("ANTHROPIC_BASE_URL", launch.base_url),
        ("ANTHROPIC_AUTH_TOKEN", launch.api_key),
        ("ANTHROPIC_API_KEY", launch.api_key),
        (KEY_VAR, launch.api_key),
        (BASE_URL_VAR, launch.base_url),
    ]
    .into_iter()
    .collect()
}

/// A shell word in single quotes, so that nothing in it expands.
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// A TOML basic string. Model names are plain, but a quote or backslash must
/// not end the string early.
fn toml_string(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "sk-liquid-SECRET";

    #[test]
    fn the_cap_header_never_rounds_the_cap() {
        for (cap, text) in [
            (1.0, "1.00"),
            (0.5, "0.50"),
            (0.29, "0.29"),
            (0.005, "0.005"),
            (0.004, "0.004"),
            (1.999, "1.999"),
            (0.00001, "0.00001"),
        ] {
            assert_eq!(cap_text(cap), text);
        }
    }

    #[test]
    fn a_flag_that_the_plan_sets_once_is_a_clash() {
        let plan = Plan::new("t").args(["--model", "m", "-c", "a=1", "-c", "b=2"]);
        let extra = |args: &[&str]| args.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert_eq!(
            clashes(&plan, &extra(&["--model=x", "--yolo"])),
            ["--model"]
        );
        assert!(clashes(&plan, &extra(&["-c", "c=3", "--yolo"])).is_empty());
    }

    #[test]
    fn the_resume_verb_follows_the_resume_option() {
        assert_eq!(find("claude").unwrap().caps.resume_verb(), "Resume");
        assert_eq!(find("openclaw").unwrap().caps.resume_verb(), "Start");
    }

    fn launch<'a>(model: &'a str, cap: Option<f64>) -> Launch<'a> {
        Launch {
            base_url: "https://x.test",
            api_key: KEY,
            model,
            cap_usd: cap,
            ..Launch::default()
        }
    }

    /// What every tool shows or writes for a launch: the plan and the guide.
    fn everything(tool: &Tool, launch: &Launch<'_>) -> String {
        let mut text = String::new();
        if let Some(plan) = tool.plan(launch) {
            text += &format!("{:?} {:?}\n", plan.args, plan.env);
            for file in &plan.files {
                text += &file.contents;
            }
        }
        let guide = tool.guide(launch);
        for field in &guide.fields {
            text += &format!("{} {}\n", field.label, field.value);
        }
        for snippet in &guide.snippets {
            text += &snippet.code;
        }
        for note in &guide.notes {
            text += note;
        }
        text
    }

    /// The deployment of a buyer's own cloud has a `/` in its name. Each tool
    /// that names a model must carry it whole, and any file it writes must
    /// still parse.
    #[test]
    fn every_tool_carries_a_name_on_a_buyers_own_cloud_whole() {
        const NAME: &str = "byok-anthropic/claude-opus-5-5";
        // Tools that hold no chat model name: the vector databases, the
        // embedding library, the MCP server, and the apps that list every model
        // or have no model setting.
        let without = [
            "pgvector",
            "pinecone",
            "qdrant",
            "mcp",
            "llamaindex",
            "openwebui",
            "comfyui",
        ];
        let mut failures = vec![];
        for tool in every_tool() {
            let launch = Launch {
                subagent_model: Some(NAME),
                ..launch(NAME, None)
            };
            let text = everything(tool, &launch);
            if !without.contains(&tool.id) && !text.contains(NAME) {
                failures.push(format!("{} drops the name", tool.id));
            }
            for file in tool.plan(&launch).into_iter().flat_map(|plan| plan.files) {
                if file.home_path.ends_with(".json")
                    && let Err(e) = serde_json::from_str::<serde_json::Value>(&file.contents)
                {
                    failures.push(format!("{} writes bad JSON: {e}", tool.id));
                }
                if file.home_path.ends_with(".toml")
                    && let Err(e) = file.contents.parse::<toml::Table>()
                {
                    failures.push(format!("{} writes bad TOML: {e}", tool.id));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    fn every_tool() -> impl Iterator<Item = &'static Tool> {
        all().iter().copied()
    }

    #[test]
    fn no_guide_holds_the_key() {
        for tool in every_tool() {
            for model in ["architect.auto", "architect.auto:smartest"] {
                let text = format!("{:?}", tool.guide(&launch(model, Some(0.5))));
                assert!(!text.contains(KEY), "{} guide holds the key", tool.id);
            }
        }
    }

    #[test]
    fn no_plan_puts_the_key_in_an_argument_or_a_file() {
        for tool in every_tool() {
            let Some(plan) = tool.plan(&launch("architect.auto:smartest", None)) else {
                continue;
            };
            assert!(
                !plan.args.iter().any(|a| a.contains(KEY)),
                "{} puts the key in its arguments, which any user can list",
                tool.id
            );
            assert!(
                !plan.files.iter().any(|f| f.contents.contains(KEY)),
                "{} writes the key to a file",
                tool.id
            );
            assert!(
                plan.env.values().any(|(_, v)| v == KEY),
                "{} never receives the key",
                tool.id
            );
        }
    }

    /// The tools whose plan can carry a header. The others read their provider
    /// from a file that the plan does not write, so their requests carry no
    /// launcher and show as the tool alone.
    const NAMES_THE_COMMAND: [&str; 7] = [
        "claude-code",
        "codex",
        "opencode",
        "goose",
        "crush",
        "omp",
        "open-interpreter",
    ];

    #[test]
    fn a_plan_names_the_command_and_a_guide_does_not() {
        for id in NAMES_THE_COMMAND {
            let tool = find(id).unwrap();
            let plan = tool.plan(&launch("architect.auto", None)).unwrap();
            let sent = format!("{:?} {:?} {:?}", plan.args, plan.env, plan.files);
            assert!(
                sent.contains(VIA_HEADER) && sent.contains(VIA_VALUE),
                "{id} does not send {VIA_HEADER}"
            );
            let guide = format!("{:?}", tool.guide(&launch("architect.auto", None)));
            assert!(
                !guide.contains(VIA_HEADER),
                "{id}'s guide names the command"
            );
        }
    }

    #[test]
    fn a_coding_agent_accepts_another_reasoning_level_unless_a_saved_rule_decides() {
        for tool in every_tool() {
            let is_agent = tool.kind.is_startable() || tool.id == "zcode";
            // The plugin of OpenClaw sends its own headers.
            let consents = is_agent && tool.id != "openclaw";
            // Each tool quotes the setting in its own format, so only the
            // letters count.
            let says = |rules, value: &str| {
                let launch = Launch {
                    rules,
                    ..launch("m", None)
                };
                let mut text = everything(tool, &launch);
                text.retain(|c| c.is_ascii_alphanumeric());
                text.contains(&format!("reasoningfallback{value}"))
            };
            let id = tool.id;
            assert_eq!(says(None, "any"), consents, "{id}");
            let region = Some(r#"{"region_policy":["eu"]}"#);
            assert_eq!(says(region, "any"), consents, "{id}");
            let exact = Some(r#"{"rank":{"reasoning_fallback":"exact"}}"#);
            assert!(!says(exact, "any"), "{id} overrides the saved rule");
            assert!(!consents || says(exact, "exact"), "{id} drops the rule");
        }
    }

    #[test]
    fn a_tool_has_a_plan_exactly_when_it_can_be_started() {
        for tool in every_tool() {
            let startable = tool.kind.is_startable();
            assert_eq!(
                tool.plan(&launch("m", None)).is_some(),
                startable,
                "{}",
                tool.id
            );
            assert_eq!(tool.program.is_some(), startable, "{}", tool.id);
        }
    }

    #[test]
    fn a_plan_runs_the_program_the_tool_names() {
        for tool in every_tool() {
            if let Some(plan) = tool.plan(&launch("m", None)) {
                assert_eq!(Some(plan.program.as_str()), tool.program, "{}", tool.id);
            }
        }
    }
}
