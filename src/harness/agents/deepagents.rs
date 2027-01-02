//! This file holds the setup guide for Deep Agents Code and the plan that
//! starts it.

use super::super::{
    Caps, ConfigFile, DEFAULT_OUTPUT_TOKENS, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool,
    VIA_HEADER, VIA_VALUE,
};
use serde_json::{Map, Value, json};

pub static TOOL: Tool = Tool {
    id: "deepagents",
    name: "Deep Agents Code",
    aliases: &["dcode", "deepagents-code"],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("dcode"),
    caps: Caps {
        catalog: true,
        effort: true,
        resume: Some(&["--resume"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// The plan keeps its own Deep Agents profile here, so the settings, the
/// threads and the saved keys of the person do not change.
const PLAN_HOME_DIR: &str = ".config/arc/deepagents";

/// The name of the custom provider table.
const PROVIDER: &str = "architect";

/// The OpenAI client of Deep Agents Code adds the headers in this variable to
/// each request, one on each line. The settings file cannot hold them: a table
/// under `params` counts as the settings of one model, so a model that the
/// file does not list would send no cap.
const HEADERS_VAR: &str = "OPENAI_CUSTOM_HEADERS";

fn headers(launch: &Launch<'_>, via: bool) -> String {
    let mut lines = vec![format!("X-Title: {}", TOOL.name)];
    if via {
        lines.push(format!("{VIA_HEADER}: {VIA_VALUE}"));
    }
    for (name, value) in launch.purchase_headers() {
        lines.push(format!("{name}: {value}"));
    }
    lines.join("\n")
}

/// The settings name the variable of the key and hold no key. A table under
/// `params` or `profile` holds the limits of the model with that name.
///
/// The exchange has no search tool of Deep Agents Code, so the warning about
/// its key is off.
fn settings(launch: &Launch<'_>) -> Value {
    let mut params = Map::new();
    params.insert("use_responses_api".into(), Value::from(false));
    params.insert("stream_usage".into(), Value::from(true));
    params.insert(
        "max_tokens".into(),
        Value::from(launch.output_tokens.unwrap_or(DEFAULT_OUTPUT_TOKENS)),
    );
    if let Some(effort) = launch.effort {
        params.insert("reasoning_effort".into(), Value::from(effort));
    }
    let mut profile = Map::new();
    let mut models = vec![];
    for (id, card) in launch.listed_models() {
        let chosen = id == launch.model;
        models.push(id);
        if let Some(limit) = card.and_then(|card| card.output_limit()) {
            params.insert(id.to_owned(), json!({ "max_tokens": limit }));
        }
        let window = card
            .and_then(|card| card.window())
            .or(launch.context_tokens.filter(|_| chosen));
        if let Some(window) = window {
            profile.insert(id.to_owned(), json!({ "max_input_tokens": window }));
        }
    }
    json!({
        "models": {
            "default": format!("{PROVIDER}:{}", launch.model),
            "providers": {
                PROVIDER: {
                    "display_name": "Architect Inference",
                    "class_path": "langchain_openai:ChatOpenAI",
                    "base_url": launch.v1(),
                    "api_key_env": KEY_VAR,
                    "models": models,
                    "params": params,
                    "profile": profile,
                },
            },
        },
        "warnings": { "suppress": ["tavily"] },
    })
}

fn render(config: &Value) -> String {
    toml::to_string_pretty(config).unwrap_or_default()
}

/// A resumed thread keeps the model of its last turn, so the plan also names
/// the model in an argument. The update check and the price list talk to other
/// hosts, and the first start asks for a provider, so each is off.
fn plan(launch: &Launch<'_>) -> Plan {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut plan = Plan::new("dcode")
        .args(["--model", &format!("{PROVIDER}:{}", launch.model)])
        .env("DEEPAGENTS_HOME", format!("{home}/{PLAN_HOME_DIR}"))
        .env("DEEPAGENTS_CODE_NO_UPDATE_CHECK", "1")
        .env("DEEPAGENTS_CODE_PRICES_AUTO_UPDATE", "0")
        .env("DEEPAGENTS_CODE_ONBOARDING", "0")
        .env(HEADERS_VAR, headers(launch, true))
        .key(launch);
    plan.files.push(ConfigFile {
        home_path: format!("{PLAN_HOME_DIR}/config.toml"),
        contents: render(&settings(launch)),
    });
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .snippet("~/.deepagents/config.toml", "toml", render(&settings(launch)))
        .snippet(
            "Run",
            "bash",
            format!(
                "export {KEY_VAR}=<your key>\nexport {HEADERS_VAR}=\"{}\"\ndcode",
                headers(launch, false)
            ),
        )
        .note("Merge the `[models]` tables into your file; keep your other settings.")
        .note("Deep Agents Code sends the headers to each OpenAI-compatible provider that you select in the same shell.")
        .note("`arc deepagents` keeps its own settings and threads under `~/.config/arc/deepagents`, so your `~/.deepagents` stays as it is.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch() -> Launch<'static> {
        Launch {
            base_url: "https://x.test",
            api_key: "sk-architect-test",
            model: "a/m-1.5:cheapest",
            cap_usd: Some(0.5),
            effort: Some("high"),
            context_tokens: Some(64_000),
            output_tokens: Some(8_000),
            ..Launch::default()
        }
    }

    #[test]
    fn the_plan_moves_the_home_and_sends_the_cap_for_each_model() {
        let plan = TOOL.plan(&launch()).expect("Deep Agents Code has a plan");
        assert_eq!(plan.program, "dcode");
        assert_eq!(plan.args, ["--model", "architect:a/m-1.5:cheapest"]);
        assert!(
            plan.env
                .get("DEEPAGENTS_HOME")
                .is_some_and(|home| home.ends_with(PLAN_HOME_DIR))
        );
        assert_eq!(plan.env.get(KEY_VAR), Some("sk-architect-test"));
        let sent = plan.env.get(HEADERS_VAR).expect("the plan sends headers");
        let lines: Vec<&str> = sent.lines().collect();
        assert!(lines.contains(&"X-Title: Deep Agents Code"), "{sent}");
        assert!(lines.contains(&"x-architect-cap-usd: 0.50"), "{sent}");
        assert!(
            lines.contains(&format!("{VIA_HEADER}: {VIA_VALUE}").as_str()),
            "{sent}"
        );
        let file = &plan.files[0];
        assert_eq!(file.home_path, format!("{PLAN_HOME_DIR}/config.toml"));
        assert!(!file.contents.contains("sk-architect-test"));
        let config: toml::Value = toml::from_str(&file.contents).unwrap();
        let models = &config["models"];
        assert_eq!(
            models["default"].as_str(),
            Some("architect:a/m-1.5:cheapest")
        );
        let provider = &models["providers"][PROVIDER];
        assert_eq!(provider["base_url"].as_str(), Some("https://x.test/v1"));
        assert_eq!(provider["api_key_env"].as_str(), Some(KEY_VAR));
        assert_eq!(provider["models"][0].as_str(), Some("a/m-1.5:cheapest"));
        let params = &provider["params"];
        assert_eq!(params["max_tokens"].as_integer(), Some(8_000));
        assert_eq!(params["reasoning_effort"].as_str(), Some("high"));
        assert_eq!(params["use_responses_api"].as_bool(), Some(false));
        assert_eq!(
            provider["profile"]["a/m-1.5:cheapest"]["max_input_tokens"].as_integer(),
            Some(64_000)
        );
    }

    #[test]
    fn the_guide_never_holds_the_key_and_skips_the_via_header() {
        let guide = TOOL.guide(&launch());
        let all: String = guide.snippets.iter().map(|s| s.code.as_str()).collect();
        assert!(all.contains("x-architect-cap-usd"), "{all}");
        assert!(!all.contains(VIA_HEADER), "{all}");
        assert!(!all.contains("sk-architect-test"));
    }
}
