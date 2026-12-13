//! This file holds the setup guide for Kimi Code and the plan that starts it.

use super::super::{
    Caps, ConfigFile, DEFAULT_OUTPUT_TOKENS, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool,
    VIA_HEADER, VIA_VALUE,
};
use serde_json::{Map, Value, json};

pub static TOOL: Tool = Tool {
    id: "kimi-cli",
    name: "Kimi Code",
    aliases: &["kimi"],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("kimi"),
    caps: Caps {
        catalog: true,
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// The plan keeps its own Kimi home here, so the settings, the sessions and
/// the sign-in of the person do not change.
const PLAN_HOME_DIR: &str = ".config/arc/kimi-cli";

/// The provider name that the model entries refer to.
const PROVIDER: &str = "architect";

/// Kimi sends the `custom_headers` of its provider with each request. The key
/// stays a reference to the variable that `api_key_env` names, because Kimi
/// reads no credential from the shell otherwise.
fn settings(launch: &Launch<'_>, via: bool) -> Value {
    let mut headers = Map::new();
    if via {
        headers.insert(VIA_HEADER.into(), Value::from(VIA_VALUE));
    }
    for (name, value) in launch.purchase_headers() {
        headers.insert(name.into(), Value::from(value));
    }
    let mut models = Map::new();
    for (id, card) in launch.listed_models() {
        let mut model = json!({
            "provider": PROVIDER,
            "model": id,
            "max_output_size": card
                .and_then(|card| card.output_limit())
                .or(launch.output_tokens)
                .unwrap_or(DEFAULT_OUTPUT_TOKENS),
        });
        if let Some(window) = card.and_then(|card| card.window()) {
            model["max_context_size"] = Value::from(window);
        }
        models.insert(id.to_owned(), model);
    }
    let mut provider = json!({
        "type": "openai",
        "base_url": launch.v1(),
        "api_key_env": KEY_VAR,
    });
    if !headers.is_empty() {
        provider["custom_headers"] = Value::Object(headers);
    }
    json!({
        "default_model": launch.model,
        "telemetry": false,
        "providers": { PROVIDER: provider },
        "models": models,
    })
}

fn render(config: &Value) -> String {
    toml::to_string_pretty(config).unwrap_or_default()
}

/// `KIMI_CODE_HOME` moves the data directory, so no file of the person
/// changes. The settings name the key variable and never hold the key.
fn plan(launch: &Launch<'_>) -> Plan {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut plan = Plan::new("kimi")
        .env("KIMI_CODE_HOME", format!("{home}/{PLAN_HOME_DIR}"))
        .env("KIMI_DISABLE_TELEMETRY", "1")
        .key(launch);
    plan.files.push(ConfigFile {
        home_path: format!("{PLAN_HOME_DIR}/config.toml"),
        contents: render(&settings(launch, true)),
    });
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .snippet(
            "~/.kimi-code/config.toml",
            "toml",
            render(&settings(launch, false)),
        )
        .snippet("Run", "bash", format!("export {KEY_VAR}=<your key>\nkimi"))
        .note("Merge the keys and the `[providers]` and `[models]` entries into your file; keep your other settings.")
        .note("`arc kimi-cli` keeps its own settings under `~/.config/arc/kimi-cli`, so your `~/.kimi-code` stays as it is.")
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
            ..Launch::default()
        }
    }

    #[test]
    fn the_plan_moves_the_kimi_home_and_writes_settings_with_the_cap() {
        let plan = TOOL.plan(&launch()).expect("Kimi has a plan");
        assert_eq!(plan.program, "kimi");
        assert!(plan.args.is_empty());
        assert!(
            plan.env
                .get("KIMI_CODE_HOME")
                .is_some_and(|home| home.ends_with(PLAN_HOME_DIR))
        );
        assert_eq!(plan.env.get("KIMI_DISABLE_TELEMETRY"), Some("1"));
        assert_eq!(plan.env.get(KEY_VAR), Some("sk-architect-test"));
        let file = &plan.files[0];
        assert_eq!(file.home_path, format!("{PLAN_HOME_DIR}/config.toml"));
        let config: toml::Value = toml::from_str(&file.contents).unwrap();
        assert_eq!(config["default_model"].as_str(), Some("m"));
        assert_eq!(config["telemetry"].as_bool(), Some(false));
        let provider = &config["providers"][PROVIDER];
        assert_eq!(provider["type"].as_str(), Some("openai"));
        assert_eq!(provider["base_url"].as_str(), Some("https://x.test/v1"));
        assert_eq!(provider["api_key_env"].as_str(), Some(KEY_VAR));
        let headers = &provider["custom_headers"];
        assert_eq!(headers["x-architect-cap-usd"].as_str(), Some("0.50"));
        assert_eq!(headers[VIA_HEADER].as_str(), Some(VIA_VALUE));
        let model = &config["models"]["m"];
        assert_eq!(model["model"].as_str(), Some("m"));
        assert_eq!(model["provider"].as_str(), Some(PROVIDER));
        assert!(!file.contents.contains("sk-architect-test"));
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
