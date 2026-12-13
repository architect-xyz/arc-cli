//! This file holds the setup guide for Qwen Code and the plan that starts it.

use super::super::{
    Caps, ConfigFile, DEFAULT_OUTPUT_TOKENS, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool,
    VIA_HEADER, VIA_VALUE,
};
use serde_json::{Value, json};

pub static TOOL: Tool = Tool {
    id: "qwen-code",
    name: "Qwen Code",
    aliases: &["qwen"],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("qwen"),
    caps: Caps {
        catalog: true,
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// The plan keeps its own Qwen Code home here, so the settings and the
/// sign-in of the person do not change.
const PLAN_HOME_DIR: &str = ".config/arc/qwen-code";

/// Qwen Code sends the headers of a model entry with each request. The key
/// stays a reference to the variable that `envKey` names.
fn settings(launch: &Launch<'_>, via: bool) -> Value {
    let mut headers = serde_json::Map::new();
    headers.insert("X-Title".into(), Value::from("Qwen Code"));
    if via {
        headers.insert(VIA_HEADER.into(), Value::from(VIA_VALUE));
    }
    for (name, value) in launch.purchase_headers() {
        headers.insert(name.into(), Value::from(value));
    }
    let models: Vec<Value> = launch
        .listed_models()
        .into_iter()
        .map(|(id, card)| {
            let mut generation = json!({ "customHeaders": headers });
            if let Some(window) = card.and_then(|card| card.window()) {
                generation["contextWindowSize"] = Value::from(window);
            }
            let output = card
                .and_then(|card| card.output_limit())
                .or(launch.output_tokens)
                .unwrap_or(DEFAULT_OUTPUT_TOKENS);
            generation["samplingParams"] = json!({ "max_tokens": output });
            json!({
                "id": id,
                "name": id,
                "envKey": KEY_VAR,
                "baseUrl": launch.v1(),
                "generationConfig": generation,
            })
        })
        .collect();
    json!({
        "security": { "auth": { "selectedType": "openai" } },
        "model": { "name": launch.model },
        "modelProviders": { "openai": models },
    })
}

/// `QWEN_HOME` moves the global settings directory, so no file of the person
/// changes. The settings name the key variable and never hold the key.
fn plan(launch: &Launch<'_>) -> Plan {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut plan = Plan::new("qwen")
        .env("QWEN_HOME", format!("{home}/{PLAN_HOME_DIR}"))
        .key(launch);
    plan.files.push(ConfigFile {
        home_path: format!("{PLAN_HOME_DIR}/settings.json"),
        contents: serde_json::to_string_pretty(&settings(launch, true)).unwrap_or_default(),
    });
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .snippet(
            "~/.qwen/settings.json",
            "json",
            serde_json::to_string_pretty(&settings(launch, false)).unwrap_or_default(),
        )
        .snippet("Run", "bash", format!("export {KEY_VAR}=<your key>\nqwen"))
        .note("Merge `modelProviders.openai`, `security.auth.selectedType` and `model.name` into your file; keep your other settings.")
        .note("`arc qwen-code` keeps its own settings under `~/.config/arc/qwen-code`, so your `~/.qwen` stays as it is.")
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
    fn the_plan_moves_the_qwen_home_and_writes_settings_with_the_cap() {
        let plan = TOOL.plan(&launch()).expect("Qwen Code has a plan");
        assert_eq!(plan.program, "qwen");
        assert!(plan.args.is_empty());
        assert!(
            plan.env
                .get("QWEN_HOME")
                .is_some_and(|home| home.ends_with(PLAN_HOME_DIR))
        );
        assert_eq!(plan.env.get(KEY_VAR), Some("sk-architect-test"));
        let file = &plan.files[0];
        assert_eq!(file.home_path, format!("{PLAN_HOME_DIR}/settings.json"));
        let config: Value = serde_json::from_str(&file.contents).unwrap();
        let entry = &config["modelProviders"]["openai"][0];
        assert_eq!(config["security"]["auth"]["selectedType"], "openai");
        assert_eq!(config["model"]["name"], "m");
        assert_eq!(entry["id"], "m");
        assert_eq!(entry["envKey"], KEY_VAR);
        assert_eq!(entry["baseUrl"], "https://x.test/v1");
        let headers = &entry["generationConfig"]["customHeaders"];
        assert_eq!(headers["x-architect-cap-usd"], "0.50");
        assert_eq!(headers[VIA_HEADER], VIA_VALUE);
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
