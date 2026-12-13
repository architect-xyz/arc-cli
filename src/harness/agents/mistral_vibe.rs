//! This file holds the setup guide for Mistral Vibe and the plan that starts it.

use super::super::{
    Caps, ConfigFile, DEFAULT_OUTPUT_TOKENS, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool,
    VIA_HEADER, VIA_VALUE,
};
use serde_json::{Map, Value, json};

pub static TOOL: Tool = Tool {
    id: "mistral-vibe",
    name: "Mistral Vibe",
    aliases: &["vibe"],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("vibe"),
    caps: Caps {
        catalog: true,
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// The plan keeps its own Vibe home here, so the settings, the trusted
/// folders and the sign-in of the person do not change.
const PLAN_HOME_DIR: &str = ".config/arc/mistral-vibe";

/// The provider name that the model entries refer to.
const PROVIDER: &str = "architect";

/// Vibe sends the headers of its provider with each request. The key stays a
/// reference to the variable that `api_key_env_var` names.
///
/// The model catalog, the built-in model and the update, telemetry and
/// sign-in checks of Vibe all talk to Mistral, so each is off: a request must
/// reach only the exchange.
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
            "name": id,
            "provider": PROVIDER,
            "alias": id,
            "max_output_tokens": card
                .and_then(|card| card.output_limit())
                .or(launch.output_tokens)
                .unwrap_or(DEFAULT_OUTPUT_TOKENS),
        });
        if let Some(window) = card.and_then(|card| card.window()) {
            model["max_context_length"] = Value::from(window);
        }
        models.insert(id.to_owned(), model);
    }
    let mut provider = json!({
        "name": PROVIDER,
        "api_base": launch.v1(),
        "api_key_env_var": KEY_VAR,
        "api_style": "openai",
        "backend": "generic",
    });
    if !headers.is_empty() {
        provider["extra_headers"] = Value::Object(headers);
    }
    json!({
        "active_model": launch.model,
        "enable_model_catalog": false,
        "enable_builtin_models": false,
        "enable_update_checks": false,
        "enable_auto_update": false,
        "enable_telemetry": false,
        "providers": [provider],
        "models": models,
    })
}

fn render(config: &Value) -> String {
    toml::to_string_pretty(config).unwrap_or_default()
}

/// `VIBE_HOME` moves the settings directory, so no file of the person
/// changes. The settings name the key variable and never hold the key.
fn plan(launch: &Launch<'_>) -> Plan {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut plan = Plan::new("vibe")
        .env("VIBE_HOME", format!("{home}/{PLAN_HOME_DIR}"))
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
            "~/.vibe/config.toml",
            "toml",
            render(&settings(launch, false)),
        )
        .snippet("Run", "bash", format!("export {KEY_VAR}=<your key>\nvibe"))
        .note("Merge the keys and the `[[providers]]` and `[models]` entries into your file; keep your other settings.")
        .note("`arc mistral-vibe` keeps its own settings under `~/.config/arc/mistral-vibe`, so your `~/.vibe` stays as it is.")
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
    fn the_plan_moves_the_vibe_home_and_writes_settings_with_the_cap() {
        let plan = TOOL.plan(&launch()).expect("Vibe has a plan");
        assert_eq!(plan.program, "vibe");
        assert!(plan.args.is_empty());
        assert!(
            plan.env
                .get("VIBE_HOME")
                .is_some_and(|home| home.ends_with(PLAN_HOME_DIR))
        );
        assert_eq!(plan.env.get(KEY_VAR), Some("sk-architect-test"));
        let file = &plan.files[0];
        assert_eq!(file.home_path, format!("{PLAN_HOME_DIR}/config.toml"));
        let config: toml::Value = toml::from_str(&file.contents).unwrap();
        assert_eq!(config["active_model"].as_str(), Some("m"));
        assert_eq!(config["enable_model_catalog"].as_bool(), Some(false));
        let provider = &config["providers"][0];
        assert_eq!(provider["api_base"].as_str(), Some("https://x.test/v1"));
        assert_eq!(provider["api_key_env_var"].as_str(), Some(KEY_VAR));
        let headers = &provider["extra_headers"];
        assert_eq!(headers["x-architect-cap-usd"].as_str(), Some("0.50"));
        assert_eq!(headers[VIA_HEADER].as_str(), Some(VIA_VALUE));
        let model = &config["models"]["m"];
        assert_eq!(model["name"].as_str(), Some("m"));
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
