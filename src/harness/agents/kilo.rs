//! This file holds the setup guide for Kilo Code and the plan that starts it.

use super::super::{
    Caps, DEFAULT_OUTPUT_TOKENS, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool, VIA_HEADER,
    VIA_VALUE,
};
use serde_json::{Map, Value, json};

pub static TOOL: Tool = Tool {
    id: "kilo",
    name: "Kilo Code",
    aliases: &["kilocode"],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("kilo"),
    caps: Caps {
        catalog: true,
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// The provider name that the model reference names.
const PROVIDER: &str = "architect";

/// Kilo sends the headers of its provider with each request, and the key
/// stays a reference to an environment variable.
///
/// `enabled_providers` keeps Kilo from fetching the model list of the Kilo
/// gateway, so a request reaches only the exchange.
fn config(launch: &Launch<'_>, via: bool) -> Value {
    let mut headers = Map::new();
    if via {
        headers.insert(VIA_HEADER.into(), Value::from(VIA_VALUE));
    }
    for (name, value) in launch.purchase_headers() {
        headers.insert(name.into(), Value::from(value));
    }
    let models: Map<String, Value> = launch
        .listed_models()
        .into_iter()
        .map(|(id, card)| {
            let mut entry = json!({ "name": id });
            if let Some(window) = card.and_then(|card| card.window()) {
                let output = card
                    .and_then(|card| card.output_limit())
                    .or(launch.output_tokens)
                    .unwrap_or(DEFAULT_OUTPUT_TOKENS);
                entry["limit"] = json!({ "context": window, "output": output });
            }
            (id.to_owned(), entry)
        })
        .collect();
    json!({
        "$schema": "https://app.kilo.ai/config.json",
        "provider": {
            PROVIDER: {
                "npm": "@ai-sdk/openai-compatible",
                "name": "Architect Inference",
                "options": {
                    "baseURL": launch.v1(),
                    "apiKey": format!("{{env:{KEY_VAR}}}"),
                    "headers": headers,
                },
                "models": models,
            }
        },
        "enabled_providers": [PROVIDER],
        "autoupdate": false,
        "share": "disabled",
    })
}

/// `KILO_CONFIG_CONTENT` overrides the project and global config at run time,
/// so no file of the person changes. The `model` key picks the model that the
/// session starts on.
fn plan(launch: &Launch<'_>) -> Plan {
    let mut config = config(launch, true);
    config["model"] = Value::from(format!("{PROVIDER}/{}", launch.model));
    Plan::new("kilo")
        .env("KILO_CONFIG_CONTENT", config.to_string())
        .key(launch)
}

fn guide(launch: &Launch<'_>) -> Guide {
    let mut config = config(launch, false);
    config["model"] = Value::from(format!("{PROVIDER}/{}", launch.model));
    Guide::default()
        .snippet(
            "~/.config/kilo/kilo.json",
            "json",
            serde_json::to_string_pretty(&config).unwrap_or_default(),
        )
        .snippet("Run", "bash", format!("export {KEY_VAR}=<your key>\nkilo"))
        .note("Merge the `provider`, `model` and `enabled_providers` keys into your file; keep your other settings.")
        .note("The Kilo Code extension for VS Code has an OpenAI Compatible provider: paste the base URL, the key and the model there.")
        .note("`arc kilo` passes its settings in `KILO_CONFIG_CONTENT`, so your own `kilo.json` stays as it is.")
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
    fn the_plan_passes_the_config_in_the_environment_with_the_cap() {
        let plan = TOOL.plan(&launch()).expect("Kilo has a plan");
        assert_eq!(plan.program, "kilo");
        assert!(plan.args.is_empty());
        assert!(plan.files.is_empty());
        assert_eq!(plan.env_value(KEY_VAR), Some("sk-architect-test"));
        let raw = plan.env_value("KILO_CONFIG_CONTENT").expect("config");
        assert!(!raw.contains("sk-architect-test"));
        let config: Value = serde_json::from_str(raw).unwrap();
        assert_eq!(config["model"].as_str(), Some("architect/m"));
        assert_eq!(config["enabled_providers"][0].as_str(), Some(PROVIDER));
        let provider = &config["provider"][PROVIDER];
        assert_eq!(
            provider["options"]["baseURL"].as_str(),
            Some("https://x.test/v1")
        );
        let headers = &provider["options"]["headers"];
        assert_eq!(headers["x-architect-cap-usd"].as_str(), Some("0.50"));
        assert_eq!(headers[VIA_HEADER].as_str(), Some(VIA_VALUE));
        assert_eq!(provider["models"]["m"]["name"].as_str(), Some("m"));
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
