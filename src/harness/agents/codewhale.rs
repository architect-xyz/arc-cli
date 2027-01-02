//! This file holds the setup guide for Codewhale and the plan that starts it.

use super::super::{
    Caps, ConfigFile, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool, VIA_HEADER, VIA_VALUE,
};
use serde_json::{Map, Value, json};

pub static TOOL: Tool = Tool {
    id: "codewhale",
    name: "Codewhale",
    aliases: &["codew"],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("codewhale"),
    caps: Caps {
        model_filter: true,
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// The plan keeps its own Codewhale home here, so the settings, the sessions
/// and the saved keys of the person do not change.
const PLAN_HOME_DIR: &str = ".config/arc/codewhale";

/// The name of the custom provider table.
const PROVIDER: &str = "architect";

/// The model list takes the saved filters from this header, because Codewhale
/// makes the address of the list itself.
const FILTER_HEADER: &str = "x-architect-model-filter";

/// Codewhale sends the headers of its provider with each request, and with
/// each read of the model list. The key stays a reference to the variable that
/// `api_key_env` names.
///
/// Telemetry, the update check and the shared model catalog talk to other
/// hosts, so each is off.
fn settings(launch: &Launch<'_>, via: bool) -> Value {
    let mut headers = Map::new();
    headers.insert("X-Title".into(), Value::from(TOOL.name));
    if via {
        headers.insert(VIA_HEADER.into(), Value::from(VIA_VALUE));
    }
    for (name, value) in launch.purchase_headers() {
        headers.insert(name.into(), Value::from(value));
    }
    if let Some(filter) = launch.filter {
        headers.insert(FILTER_HEADER.into(), Value::from(filter));
    }
    let mut provider = json!({
        "kind": "openai-compatible",
        "base_url": launch.v1(),
        "api_key_env": KEY_VAR,
        "model": launch.model,
        "http_headers": headers,
    });
    if let Some(window) = launch.context_tokens {
        provider["context_window"] = Value::from(window);
    }
    json!({
        "provider": PROVIDER,
        "telemetry": false,
        "check_for_updates": false,
        "catalog": { "auto_refresh": false },
        "providers": { PROVIDER: provider },
    })
}

fn render(config: &Value) -> String {
    toml::to_string_pretty(config).unwrap_or_default()
}

/// Codewhale reads its output limit only from the environment.
fn plan(launch: &Launch<'_>) -> Plan {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut plan = Plan::new("codewhale")
        .env("CODEWHALE_HOME", format!("{home}/{PLAN_HOME_DIR}"))
        .env("CODEWHALE_TELEMETRY", "0")
        .key(launch);
    if let Some(tokens) = launch.output_tokens {
        plan.env
            .set("CODEWHALE_MAX_OUTPUT_TOKENS", tokens.to_string());
    }
    plan.files.push(ConfigFile {
        home_path: format!("{PLAN_HOME_DIR}/config.toml"),
        contents: render(&settings(launch, true)),
    });
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .snippet(
            "~/.codewhale/config.toml",
            "toml",
            render(&settings(launch, false)),
        )
        .snippet("Run", "bash", format!("export {KEY_VAR}=<your key>\ncodewhale"))
        .note("Merge the keys and the `[providers]` entry into your file; keep your other settings.")
        .note("`arc codewhale` keeps its own settings under `~/.config/arc/codewhale`, so your `~/.codewhale` stays as it is.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch() -> Launch<'static> {
        Launch {
            base_url: "https://x.test",
            api_key: "sk-architect-test",
            model: "m",
            cap_usd: Some(0.5),
            filter: Some("cost_tier=low"),
            context_tokens: Some(64_000),
            output_tokens: Some(8_000),
            ..Launch::default()
        }
    }

    #[test]
    fn the_plan_moves_the_home_and_writes_settings_with_the_cap() {
        let plan = TOOL.plan(&launch()).expect("Codewhale has a plan");
        assert_eq!(plan.program, "codewhale");
        assert!(plan.args.is_empty());
        assert!(
            plan.env
                .get("CODEWHALE_HOME")
                .is_some_and(|home| home.ends_with(PLAN_HOME_DIR))
        );
        assert_eq!(plan.env.get("CODEWHALE_TELEMETRY"), Some("0"));
        assert_eq!(plan.env.get("CODEWHALE_MAX_OUTPUT_TOKENS"), Some("8000"));
        assert_eq!(plan.env.get(KEY_VAR), Some("sk-architect-test"));
        let file = &plan.files[0];
        assert_eq!(file.home_path, format!("{PLAN_HOME_DIR}/config.toml"));
        assert!(!file.contents.contains("sk-architect-test"));
        let config: toml::Value = toml::from_str(&file.contents).unwrap();
        assert_eq!(config["provider"].as_str(), Some(PROVIDER));
        assert_eq!(config["telemetry"].as_bool(), Some(false));
        let provider = &config["providers"][PROVIDER];
        assert_eq!(provider["base_url"].as_str(), Some("https://x.test/v1"));
        assert_eq!(provider["api_key_env"].as_str(), Some(KEY_VAR));
        assert_eq!(provider["model"].as_str(), Some("m"));
        assert_eq!(provider["context_window"].as_integer(), Some(64_000));
        let headers = &provider["http_headers"];
        assert_eq!(headers["X-Title"].as_str(), Some("Codewhale"));
        assert_eq!(headers["x-architect-cap-usd"].as_str(), Some("0.50"));
        assert_eq!(headers[FILTER_HEADER].as_str(), Some("cost_tier=low"));
        assert_eq!(headers[VIA_HEADER].as_str(), Some(VIA_VALUE));
    }

    #[test]
    fn the_guide_never_holds_the_key_and_skips_the_via_header() {
        let guide = TOOL.guide(&launch());
        let config = &guide.snippets[0].code;
        assert!(config.contains("x-architect-cap-usd"), "{config}");
        assert!(!config.contains(VIA_HEADER), "{config}");
        assert!(!config.contains("sk-architect-test"));
    }
}
