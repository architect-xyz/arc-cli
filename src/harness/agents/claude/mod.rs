//! This file holds the setup guide for Claude Code and the plan that starts it.
pub(in crate::harness) mod agent_sdk;
pub mod header;
mod key_source;
pub mod order;

use super::super::env::Env;
use super::super::{
    Caps, Dialect, Guide, Kind, Launch, Plan, Tool, VIA_HEADER, VIA_VALUE, recipes,
};
use crate::claude_home::ClaudeHome;
use anyhow::{Result, bail};
pub use key_source::refuse_own_key;
use order::Start;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub static TOOL: Tool = Tool {
    id: "claude-code",
    name: "Claude Code",
    aliases: &["claude"],
    kind: Kind::Launch,
    dialect: Dialect::Anthropic,
    program: Some("claude"),
    caps: Caps {
        model_filter: true,
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// Short model names for `--model` and for `main/sub` in `arc claude` and
/// `arc opencode`. Change the ids here when a new model version comes out.
pub const ALIASES: &[(&str, &str)] = &[
    ("opus", "claude-opus-5-5"),
    ("fable", "claude-fable-5-1"),
    ("sonnet", "claude-sonnet-5-5"),
    ("haiku", "claude-haiku-5-5"),
    ("kimi", "kimi-k3.1-pro"),
    ("glm", "glm-5.3"),
    ("argon", "gemini-4-argon"),
    ("astra", "gpt-6-astra"),
    ("qwen", "qwen3.8-max"),
    ("auto", "architect.auto"),
];

/// These variables get the subagent model. The other model variables get the
/// main model. Claude Code sends some side calls to its `sonnet` model, so
/// that variable is here too.
const SUBAGENT_VARIABLES: [&str; 5] = [
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
    "CLAUDE_CODE_SUBAGENT_MODEL",
];

/// The model for the classifier requests of Claude Code's auto mode. Without
/// it, Claude Code uses `ANTHROPIC_DEFAULT_SONNET_MODEL`, which is the
/// subagent model. A classifier model that Anthropic sets for the account
/// takes priority, and Claude Code then writes "ignoring
/// CLAUDE_CODE_AUTO_MODE_MODEL" to its debug log.
const AUTO_MODE_VARIABLE: &str = "CLAUDE_CODE_AUTO_MODE_MODEL";

/// Variables in a Claude Code settings file that replace what the launch
/// sets: the key, the router and the headers. The launch does not check the
/// workspace of that key. The headers hold the cap, and a header can hold a
/// key of the person.
const CREDENTIAL_VARIABLES: [&str; 4] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
    HEADERS_VARIABLE,
];

const HEADERS_VARIABLE: &str = "ANTHROPIC_CUSTOM_HEADERS";

/// The settings files that Claude Code can read when it starts in `dir` with
/// the config directory `user`: the `.claude` folder of `dir` and of each
/// folder above it, and `user`. Above `dir`, the `.claude` folder of `home` is
/// the config directory of a plain `claude`, which `arc claude` does not
/// use, so it counts only when `dir` is `home`.
pub fn settings_files(home: &Path, user: &Path, dir: &Path) -> Vec<PathBuf> {
    dir.ancestors()
        .filter(|folder| *folder != home || *folder == dir)
        .map(|folder| folder.join(".claude"))
        .chain([user.to_path_buf()])
        .flat_map(|folder| ["settings.json", "settings.local.json"].map(|name| folder.join(name)))
        .collect()
}

/// Refuses a launch when one of `files` sets a key or a router for Claude
/// Code. A missing file, or a file that is not JSON, sets nothing.
pub fn refuse_credential_settings(files: &[PathBuf]) -> Result<()> {
    for path in files {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let Ok(settings) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let set: Vec<&str> = CREDENTIAL_VARIABLES
            .into_iter()
            .filter(|name| !settings["env"][name].is_null())
            .collect();
        if !set.is_empty() {
            bail!(
                "{} sets {} for Claude Code, and this replaces the key, router or headers of `arc claude`. \
                 Remove {} from its `env`, or start `claude` without `arc`.",
                path.display(),
                set.join(", "),
                if set.len() == 1 { "it" } else { "them" }
            );
        }
    }
    Ok(())
}

/// The variable that holds the key for the MCP server of the exchange. Claude
/// Code expands `${...}` in the server's headers, but it hides the
/// `ANTHROPIC_*` variables from that expansion. A variable keeps the key out
/// of the process arguments, where other users of the machine can read it.
const MCP_KEY_VARIABLE: &str = "INFERENCE_MCP_KEY";

/// The model for the main agent and the model for subagents and background
/// calls.
#[derive(Debug, PartialEq)]
pub struct Spec {
    pub main: String,
    pub subagent: String,
    /// Whether the text named the subagent model. When it did not, a saved
    /// subagent model replaces the default in `subagent`.
    pub subagent_named: bool,
}

impl Spec {
    /// Reads `main/sub`, or `main` for `main/auto`. Returns `None` if the text
    /// is for Claude Code, such as a prompt. Text without a `/` must be an
    /// alias, because some Claude Code subcommands (`setup-token`) look like
    /// model ids. Text with one `/` and no spaces must name two models. The
    /// deployment of a buyer's own cloud, `byok-<cloud>/<model>`, is one name.
    pub fn parse(text: &str) -> Result<Option<Self>> {
        Self::parse_with(text, &BTreeMap::new())
    }

    /// Like [`Self::parse`], and `user` holds the aliases that the person saved.
    pub fn parse_with(text: &str, user: &BTreeMap<String, String>) -> Result<Option<Self>> {
        Ok(Self::roles(text, user)?.map(|(main, subagent)| Self {
            subagent_named: subagent.is_some(),
            subagent: subagent.unwrap_or_else(|| "architect.auto".to_string()),
            main,
        }))
    }

    /// Like [`Self::parse`], but a lone `main` runs the subagents too.
    #[cfg(test)]
    pub fn parse_uniform(text: &str) -> Result<Option<Self>> {
        Self::parse_uniform_with(text, &BTreeMap::new())
    }

    /// Like `parse_uniform`, and `user` holds the aliases that the person saved.
    pub fn parse_uniform_with(text: &str, user: &BTreeMap<String, String>) -> Result<Option<Self>> {
        Ok(Self::roles(text, user)?.map(|(main, subagent)| Self {
            subagent_named: subagent.is_some(),
            subagent: subagent.unwrap_or_else(|| main.clone()),
            main,
        }))
    }

    /// The main model, and the subagent model when the text names one.
    fn roles(
        text: &str,
        user: &BTreeMap<String, String>,
    ) -> Result<Option<(String, Option<String>)>> {
        if text.contains(char::is_whitespace) {
            return Ok(None);
        }
        let Some((main, rest)) = take_name(text) else {
            return Ok(None);
        };
        let subagent = match rest {
            None => None,
            Some(rest) => match take_name(rest) {
                Some((subagent, None)) => Some(subagent),
                _ => return Ok(None),
            },
        };
        if main.is_empty()
            || (subagent.is_none()
                && !main.starts_with(BYOK_PREFIX)
                && alias_with(main, user).is_none())
        {
            return Ok(None);
        }
        let model = |name| model_with(name, user);
        Ok(Some((model(main)?, subagent.map(model).transpose()?)))
    }

    /// Opus for the main agent and Auto for the rest.
    pub fn default_roles() -> Self {
        Self::parse("opus/auto")
            .ok()
            .flatten()
            .expect("opus and auto are aliases")
    }
}

/// The start of the name of a deployment on a buyer's own cloud account. The
/// exchange gives no seller a handle that starts with it, so a name that does
/// is one model, `byok-<cloud>/<model>`, and not `main/sub`.
const BYOK_PREFIX: &str = "byok-";

/// The first model name of `text`, and what follows its `/`.
fn take_name(text: &str) -> Option<(&str, Option<&str>)> {
    let from = if text.starts_with(BYOK_PREFIX) {
        text.find('/')? + 1
    } else {
        0
    };
    match text[from..].find('/') {
        Some(at) => Some((&text[..from + at], Some(&text[from + at + 1..]))),
        None => Some((text, None)),
    }
}

/// Claude Code reads a trailing `[1m]` as a window of a million tokens.
const MODEL_PREFIX: &str = "cc.anthropic/";

const LONG_SUFFIX: &str = "[1m]";

/// `name` as Claude Code lists it: with `[1m]` when `long` holds the name. The
/// router adds the same suffix to the ids it lists, and removes one when it
/// reads a request, so both forms reach the same model.
pub fn listed(name: &str, long: &[String]) -> String {
    if long.iter().any(|l| l == name) {
        format!("{name}{LONG_SUFFIX}")
    } else {
        name.to_string()
    }
}

/// The model id for an alias. A ranking suffix stays: `auto:economy` gives
/// `architect.auto:economy`.
pub fn alias(name: &str) -> Option<String> {
    alias_with(name, &BTreeMap::new())
}

/// Like [`alias`], and a name in `user` is an alias too. A saved alias never
/// has the name of a built-in alias, so the order of the two lookups does not matter.
pub fn alias_with(name: &str, user: &BTreeMap<String, String>) -> Option<String> {
    let base = name.split(':').next()?;
    let id = match ALIASES.iter().find(|(alias, _)| *alias == base) {
        Some((_, id)) => *id,
        None => user.get(base)?.as_str(),
    };
    Some(format!("{id}{}", &name[base.len()..]))
}

/// Checks the name of an alias that a person saves. The name must not hide a
/// built-in alias, and must not look like a model id or a `main/sub` pair.
pub fn check_alias_name(name: &str) -> Result<()> {
    if ALIASES.iter().any(|(alias, _)| *alias == name) {
        bail!("`{name}` is a built-in alias and cannot change");
    }
    let plain = !name.is_empty()
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !plain || name.starts_with(BYOK_PREFIX) || matches!(name, "off" | "none" | "list" | "ls") {
        bail!(
            "`{name}` cannot be an alias: use lowercase letters, digits, `-` and `_`, start with a letter, and do not use `off`, `none`, `list`, `ls` or a name that starts with `{BYOK_PREFIX}`"
        );
    }
    Ok(())
}

/// The model id for an alias, or the name itself when it looks like a model id.
pub fn model(name: &str) -> Result<String> {
    model_with(name, &BTreeMap::new())
}

/// Like [`model`], and a name in `user` is an alias too.
pub fn model_with(name: &str, user: &BTreeMap<String, String>) -> Result<String> {
    if let Some(id) = alias_with(name, user) {
        return Ok(id);
    }
    let body = match name
        .strip_prefix(BYOK_PREFIX)
        .and_then(|rest| rest.split_once('/'))
    {
        Some((cloud, model)) if !cloud.is_empty() && !model.is_empty() && !model.contains('/') => {
            format!("{cloud}-{model}")
        }
        _ => name.to_string(),
    };
    let is_id = body.contains(['-', '.'])
        && body
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._:".contains(c));
    if !is_id {
        let aliases: Vec<_> = ALIASES
            .iter()
            .map(|(alias, _)| *alias)
            .chain(user.keys().map(String::as_str))
            .collect();
        bail!(
            "unknown model `{name}`: use a model id or one of {}",
            aliases.join(", ")
        );
    }
    Ok(name.to_string())
}

fn variables(launch: &Launch<'_>, token: &str, via: bool) -> Vec<(String, String)> {
    let subagent = launch.subagent_model.unwrap_or(launch.model);
    let mut env: Vec<(String, String)> = recipes::get(TOOL.id)
        .expect("the claude-code recipe is embedded")
        .env(launch, token)
        .into_iter()
        // The headers of the launch, below, replace the ones of the recipe.
        .filter(|(name, _)| name != HEADERS_VARIABLE)
        .map(|(name, value)| {
            let value = match value.strip_suffix(launch.model) {
                Some(prefix) if SUBAGENT_VARIABLES.contains(&name.as_str()) => {
                    format!("{prefix}{subagent}")
                }
                _ => value,
            };
            let value = match value.strip_prefix(MODEL_PREFIX) {
                Some(model) => format!("{MODEL_PREFIX}{}", listed(model, launch.long_context)),
                None => value,
            };
            (name, value)
        })
        .collect();
    if let Some(model) = launch.auto_mode_model {
        env.push((
            AUTO_MODE_VARIABLE.to_string(),
            format!("{MODEL_PREFIX}{}", listed(model, launch.long_context)),
        ));
    }
    if let Some(tokens) = launch.context_tokens {
        env.push((
            "CLAUDE_CODE_MAX_CONTEXT_TOKENS".to_string(),
            tokens.to_string(),
        ));
    }
    // One header to a line.
    let headers: Vec<String> = via
        .then(|| format!("{VIA_HEADER}: {VIA_VALUE}"))
        .into_iter()
        .chain(
            launch
                .purchase_headers()
                .into_iter()
                .map(|(name, value)| format!("{name}: {value}")),
        )
        .chain(
            launch
                .filter
                .map(|filter| format!("x-architect-model-filter: {filter}")),
        )
        .collect();
    if !headers.is_empty() {
        env.push((HEADERS_VARIABLE.to_string(), headers.join("\n")));
    }
    env
}

fn plan(launch: &Launch<'_>) -> Plan {
    let mut plan = Plan::new("claude");
    plan.env = variables(launch, launch.api_key, true)
        .into_iter()
        .collect();
    plan.env.set(super::super::BASE_URL_VAR, launch.base_url);
    if let Some(home) = launch.claude_home {
        home_env(&mut plan.env, home);
        if let Some(settings) = &home.settings {
            plan.args = vec!["--settings".to_string(), settings.display().to_string()];
        }
        if let Some(header) = &home.header {
            let subagent = launch.subagent_model.unwrap_or(launch.model);
            header.set(&mut plan.env, header::from_shell(), subagent);
        }
    }
    if launch.add_mcp {
        plan.env.set(MCP_KEY_VARIABLE, launch.api_key);
        plan.args.push("--mcp-config".to_string());
        plan.args.push(mcp_config(launch.base_url).to_string());
    }
    match launch.claude_start {
        Start::Environment => {}
        Start::Flag => {
            if let Some(model) = plan.env.get("ANTHROPIC_MODEL") {
                let model = model.to_string();
                plan.args.extend(["--model".to_string(), model]);
            }
        }
        Start::Restored => plan.env.clear("ANTHROPIC_MODEL"),
    }
    // The rules about the key go at the end of the system prompt. The flag
    // applies to an interactive session as well as to `-p`.
    plan.args.push("--append-system-prompt".to_string());
    plan.args
        .push(super::super::agent_instructions(Some(launch.base_url)));
    plan
}

/// Points Claude Code at the config directory of `arc claude`. When the
/// shell sets `CLAUDE_SECURESTORAGE_CONFIG_DIR`, Claude Code reads a stored
/// login from the directory that it names and not from `dir`.
fn home_env(env: &mut Env, home: &ClaudeHome) {
    env.set("CLAUDE_CONFIG_DIR", home.dir.display().to_string());
    env.clear("CLAUDE_SECURESTORAGE_CONFIG_DIR");
}

/// The MCP server of the exchange, with the key of the launch. The session
/// can then buy images, speech and video with the same key and limits as its
/// model calls.
fn mcp_config(base_url: &str) -> serde_json::Value {
    serde_json::json!({
        "mcpServers": {
            crate::commands::mcp::SERVER: {
                "type": "http",
                "url": crate::commands::mcp::mcp_url(base_url),
                "headers": { "Authorization": format!("Bearer ${{{MCP_KEY_VARIABLE}}}") },
            }
        }
    })
}

fn guide(launch: &Launch<'_>) -> Guide {
    let key = Launch::key_ref();
    let exports: String = variables(launch, &key, false)
        .iter()
        .map(|(k, v)| format!("export {k}=\"{v}\"\n"))
        .collect();
    let settings: serde_json::Map<String, serde_json::Value> =
        variables(launch, "<your key>", false)
            .into_iter()
            .map(|(k, v)| (k, v.into()))
            .collect();
    Guide::default()
        .snippet("Shell", "bash", format!("{exports}claude"))
        .snippet(
            ".claude/settings.local.json",
            "json",
            serde_json::to_string_pretty(&serde_json::json!({ "env": settings }))
                .unwrap_or_default(),
        )
        .note("The base URL has no /v1: Claude Code adds /v1/messages.")
        .note(
            "ANTHROPIC_API_KEY stays empty. Claude Code sends it as x-api-key next to the token, so your Anthropic key would reach the exchange.",
        )
        .note(
            "Claude Code also sends the key of an apiKeyHelper setting or of an API key login. If `claude auth status` shows an apiKeySource, also run `export CLAUDE_CONFIG_DIR=\"$HOME/.config/arc/claude\"`. That directory has no login and none of your user settings.",
        )
        .note(
            "Do not run `claude auth logout` for this: it also signs out your normal claude. A project .claude/settings.json still applies, so remove an apiKeyHelper from it.",
        )
        .note("Do not sign out of a Claude subscription: your Anthropic login stays as it is.")
        .note("Keep a settings file with a key out of version control.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch<'a>(model: &'a str, cap: Option<f64>) -> Launch<'a> {
        Launch {
            base_url: "https://x.test",
            api_key: "k",
            model,
            cap_usd: cap,
            ..Launch::default()
        }
    }

    #[test]
    fn the_settings_files_run_from_the_folder_up_and_include_the_config_directory() {
        let user = Path::new("/h/.config/arc/claude");
        let shown = |dir: &str| -> Vec<String> {
            settings_files(Path::new("/h"), user, Path::new(dir))
                .iter()
                .map(|p| p.display().to_string())
                .collect()
        };
        assert_eq!(
            shown("/w/p"),
            [
                "/w/p/.claude/settings.json",
                "/w/p/.claude/settings.local.json",
                "/w/.claude/settings.json",
                "/w/.claude/settings.local.json",
                "/.claude/settings.json",
                "/.claude/settings.local.json",
                "/h/.config/arc/claude/settings.json",
                "/h/.config/arc/claude/settings.local.json",
            ]
        );
        assert!(
            !shown("/h/p").contains(&"/h/.claude/settings.json".to_string()),
            "the plain claude keeps its own key and router"
        );
        assert!(shown("/h").contains(&"/h/.claude/settings.json".to_string()));
    }

    #[test]
    fn a_settings_file_with_a_key_or_router_stops_the_launch() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        let fine = write(
            "a.json",
            r#"{"env":{"DISABLE_TELEMETRY":"1"},"model":"opus"}"#,
        );
        let broken = write("b.json", "not json");
        let missing = dir.path().join("missing.json");
        refuse_credential_settings(&[fine.clone(), broken, missing]).unwrap();

        let key = write(
            "c.json",
            r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"sk-liquid-old","ANTHROPIC_BASE_URL":"https://x"}}"#,
        );
        let e = refuse_credential_settings(&[fine, key])
            .unwrap_err()
            .to_string();
        assert!(e.contains("c.json"), "{e}");
        assert!(
            e.contains("ANTHROPIC_AUTH_TOKEN, ANTHROPIC_BASE_URL"),
            "{e}"
        );
    }

    #[test]
    fn a_deployment_on_my_own_cloud_is_one_model_and_not_main_and_sub() {
        let spec = |text| Spec::parse(text).unwrap().unwrap();
        let byok = "byok-anthropic/claude-opus-5-5";
        assert_eq!(
            (spec(byok).main.as_str(), spec(byok).subagent.as_str()),
            (byok, "architect.auto")
        );
        let both = spec("byok-anthropic/claude-opus-5-5/auto");
        assert_eq!(
            (both.main.as_str(), both.subagent.as_str()),
            (byok, "architect.auto")
        );
        let both = spec("opus/byok-anthropic/claude-haiku-5-5");
        assert_eq!(
            (both.main.as_str(), both.subagent.as_str()),
            ("claude-opus-5-5", "byok-anthropic/claude-haiku-5-5")
        );
        let uniform = Spec::parse_uniform(byok).unwrap().unwrap();
        assert_eq!(
            (uniform.main.as_str(), uniform.subagent.as_str()),
            (byok, byok)
        );
        assert_eq!(Spec::parse("byok-anthropic").unwrap(), None);
        assert!(model("byok-anthropic/claude-opus-5-5").is_ok());
        assert!(model("byok-a/b/c").is_err());
        assert!(model("other/claude-opus-5-5").is_err());
    }

    #[test]
    fn a_name_with_a_long_window_gets_the_suffix_that_the_list_shows() {
        let long = ["byok-anthropic/claude-opus-5-5".to_string()];
        let launch = Launch {
            long_context: &long,
            subagent_model: Some("claude-haiku-5-5"),
            ..launch("byok-anthropic/claude-opus-5-5", None)
        };
        let plan = plan(&launch);
        assert_eq!(
            plan.env.get("ANTHROPIC_MODEL"),
            Some("cc.anthropic/byok-anthropic/claude-opus-5-5[1m]")
        );
        assert_eq!(
            plan.env.get("CLAUDE_CODE_SUBAGENT_MODEL"),
            Some("cc.anthropic/claude-haiku-5-5")
        );
        assert_eq!(listed("claude-haiku-5-5", &long), "claude-haiku-5-5");
    }

    #[test]
    fn a_saved_alias_cannot_hide_a_built_in_name_or_look_like_a_model() {
        for bad in [
            "opus", "auto", "off", "list", "Fast", "a/b", "a:b", "9x", "", "byok-x", "kimi-k3 ",
        ] {
            assert!(check_alias_name(bad).is_err(), "{bad}");
        }
        for good in ["fast", "deep-think", "my_model2"] {
            assert!(check_alias_name(good).is_ok(), "{good}");
        }
    }

    #[test]
    fn other_text_goes_to_claude_code() {
        for text in [
            "-p",
            "fix the bug",
            "hi",
            "setup-token",
            "/tmp/x.md",
            "a/b/c",
        ] {
            assert_eq!(Spec::parse(text).unwrap(), None, "{text}");
        }
    }

    #[test]
    fn an_unknown_model_in_a_spec_is_an_error() {
        let error = Spec::parse("opus/nope").unwrap_err().to_string();
        assert!(error.contains("`nope`"), "{error}");
    }

    #[test]
    fn subagent_variables_get_the_subagent_model() {
        let mut launch = launch("claude-opus-5-5", None);
        launch.subagent_model = Some("architect.auto:smartest");
        let plan = plan(&launch);
        let models: Vec<_> = plan
            .env
            .values()
            .filter(|(name, _)| name.ends_with("_MODEL"))
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        assert_eq!(
            models,
            [
                "ANTHROPIC_DEFAULT_HAIKU_MODEL=cc.anthropic/architect.auto:smartest",
                "ANTHROPIC_DEFAULT_OPUS_MODEL=cc.anthropic/claude-opus-5-5",
                "ANTHROPIC_DEFAULT_SONNET_MODEL=cc.anthropic/architect.auto:smartest",
                "ANTHROPIC_MODEL=cc.anthropic/claude-opus-5-5",
                "CLAUDE_CODE_SUBAGENT_MODEL=cc.anthropic/architect.auto:smartest",
            ]
        );
        assert_eq!(
            plan.env.get("ANTHROPIC_DEFAULT_OPUS_MODEL_NAME"),
            Some("claude-opus-5-5"),
            "the /model picker names the model and not the Opus slot"
        );
        assert_eq!(
            plan.env.get("ANTHROPIC_DEFAULT_SONNET_MODEL_NAME"),
            Some("architect.auto:smartest")
        );
        assert_eq!(
            plan.env.get("ANTHROPIC_CUSTOM_HEADERS"),
            Some(
                "x-architect-via: arc-cli\nx-architect-cap-usd: 1.00\nx-architect-reasoning-fallback: any"
            ),
            "Auto with :smartest on the subagent side needs a cap"
        );
    }

    #[test]
    fn the_guide_sets_the_headers_one_time_with_the_ones_of_the_launch() {
        let shell = &guide(&launch("claude-opus-5-5", Some(0.5))).snippets[0].code;
        assert_eq!(shell.matches(HEADERS_VARIABLE).count(), 1, "{shell}");
        assert!(
            shell.contains("=\"x-architect-cap-usd: 0.50\nx-architect-reasoning-fallback: any\"\n"),
            "{shell}"
        );
    }

    #[test]
    fn the_auto_mode_model_is_set_only_when_saved_and_a_score_ranking_needs_a_cap() {
        let mut launch = launch("claude-opus-5-5", None);
        assert_eq!(plan(&launch).env.get(AUTO_MODE_VARIABLE), None);
        let long = ["kimi-k3.1-pro".to_string()];
        launch.long_context = &long;
        launch.auto_mode_model = Some("kimi-k3.1-pro");
        assert_eq!(
            plan(&launch).env.get(AUTO_MODE_VARIABLE),
            Some("cc.anthropic/kimi-k3.1-pro[1m]")
        );
        launch.auto_mode_model = Some("architect.auto:smartest");
        let plan = plan(&launch);
        assert_eq!(
            plan.env.get(AUTO_MODE_VARIABLE),
            Some("cc.anthropic/architect.auto:smartest")
        );
        assert_eq!(
            plan.env.get("ANTHROPIC_CUSTOM_HEADERS"),
            Some(
                "x-architect-via: arc-cli\nx-architect-cap-usd: 1.00\nx-architect-reasoning-fallback: any"
            ),
            ":smartest for the checks alone still needs a cap"
        );
    }

    #[test]
    fn the_config_directory_and_the_shared_settings_reach_claude_code() {
        use std::path::PathBuf;
        let mut launch = launch("architect.auto", None);
        assert_eq!(plan(&launch).env.get("CLAUDE_CONFIG_DIR"), None);
        let separate = ClaudeHome {
            dir: PathBuf::from("/h/.config/arc/claude"),
            settings: None,
            header: None,
            tracks_model: true,
        };
        launch.claude_home = Some(&separate);
        let plan_separate = plan(&launch);
        assert_eq!(
            plan_separate.env.get("CLAUDE_CONFIG_DIR"),
            Some("/h/.config/arc/claude")
        );
        assert_eq!(plan_separate.args[0], "--append-system-prompt");
        assert_eq!(plan_separate.args.len(), 2);
        let shared = ClaudeHome {
            settings: Some(PathBuf::from("/h/.claude/settings.json")),
            ..separate.clone()
        };
        launch.claude_home = Some(&shared);
        assert_eq!(
            plan(&launch).args[..2],
            ["--settings", "/h/.claude/settings.json"]
        );
    }

    #[test]
    fn the_header_gets_the_subagent_model() {
        let mut launch = launch("claude-opus-5-5", None);
        let unseen = ClaudeHome {
            dir: PathBuf::from("/h/.config/arc/claude"),
            settings: None,
            header: None,
            tracks_model: true,
        };
        let seen = ClaudeHome {
            header: Some(header::Header {
                folder: unseen.dir.join("arc-header"),
                announcement: None,
            }),
            ..unseen.clone()
        };
        let subagent = |launch: &Launch<'_>| {
            let plan = plan(launch);
            plan.env
                .get("INFERENCE_CLAUDE_SUBAGENT")
                .map(str::to_string)
        };
        launch.claude_home = Some(&unseen);
        assert_eq!(subagent(&launch), None, "no person sees the header");
        launch.claude_home = Some(&seen);
        assert_eq!(subagent(&launch).as_deref(), Some("claude-opus-5-5"));
        launch.subagent_model = Some("architect.auto");
        assert_eq!(subagent(&launch).as_deref(), Some("architect.auto"));
    }

    #[test]
    fn the_session_gets_the_mcp_server_with_the_key_in_a_variable() {
        let mut launch = launch("architect.auto", None);
        assert_eq!(plan(&launch).args[0], "--append-system-prompt");
        launch.add_mcp = true;
        let plan = plan(&launch);
        assert_eq!(plan.env.get("INFERENCE_MCP_KEY"), Some("k"));
        assert_eq!(plan.args[0], "--mcp-config");
        let config: serde_json::Value = serde_json::from_str(&plan.args[1]).unwrap();
        assert_eq!(
            config,
            serde_json::json!({
                "mcpServers": {
                    "architect": {
                        "type": "http",
                        "url": "https://x.test/mcp",
                        "headers": { "Authorization": "Bearer ${INFERENCE_MCP_KEY}" },
                    }
                }
            }),
            "the key stays out of the arguments"
        );
    }
}
