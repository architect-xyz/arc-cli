//! This file holds the setup guide for nanobot and the plan that starts it.

use super::super::{
    Caps, ConfigFile, DEFAULT_OUTPUT_TOKENS, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool,
    VIA_HEADER, VIA_VALUE,
};
use serde_json::{Map, Value, json};

pub static TOOL: Tool = Tool {
    id: "nanobot",
    name: "nanobot",
    aliases: &[],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("nanobot"),
    caps: Caps {
        catalog: true,
        effort: true,
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// nanobot keeps its sessions and its memory next to the config file that
/// `--config` names. The plan names a file here, so the settings, the chat
/// channels and the memory of the person do not change.
const PLAN_HOME_DIR: &str = ".config/arc/nanobot";

/// The provider of nanobot for an OpenAI-compatible server.
const PROVIDER: &str = "custom";

/// nanobot sends the user agent of its OpenAI client, so `X-Title` names it.
/// It replaces `${NAME}` in the file with the variable, so the file holds no
/// key.
///
/// Each entry of `modelPresets` is one row of the model picker. `dream` is off
/// because it buys requests on a timer, with no task from the person.
fn settings(launch: &Launch<'_>, home: &str, via: bool) -> Value {
    let mut headers = Map::new();
    headers.insert("X-Title".into(), Value::from(TOOL.name));
    if via {
        headers.insert(VIA_HEADER.into(), Value::from(VIA_VALUE));
    }
    for (name, value) in launch.purchase_headers() {
        headers.insert(name.into(), Value::from(value));
    }
    let mut presets = Map::new();
    for (id, card) in launch.listed_models() {
        let chosen = id == launch.model;
        let mut preset = json!({
            "provider": PROVIDER,
            "model": id,
            "maxTokens": card
                .and_then(|card| card.output_limit())
                .or(launch.output_tokens)
                .unwrap_or(DEFAULT_OUTPUT_TOKENS),
        });
        let window = card
            .and_then(|card| card.window())
            .or(launch.context_tokens.filter(|_| chosen));
        if let Some(window) = window {
            preset["contextWindowTokens"] = Value::from(window);
        }
        if let Some(effort) = launch.effort {
            preset["reasoningEffort"] = Value::from(effort);
        }
        presets.insert(id.to_owned(), preset);
    }
    json!({
        "agents": {
            "defaults": {
                "workspace": format!("~/{home}/workspace"),
                "modelPreset": launch.model,
                "dream": { "enabled": false },
            },
        },
        "modelPresets": presets,
        "providers": {
            PROVIDER: {
                "apiBase": launch.v1(),
                "apiKey": format!("${{{KEY_VAR}}}"),
                "extraHeaders": headers,
            },
        },
    })
}

fn render(config: &Value) -> String {
    serde_json::to_string_pretty(config).unwrap_or_default() + "\n"
}

/// The terminal client of nanobot works in the current folder. The `workspace`
/// of the file holds only its memory.
fn plan(launch: &Launch<'_>) -> Plan {
    let home = std::env::var("HOME").unwrap_or_default();
    let path = format!("{PLAN_HOME_DIR}/config.json");
    let mut plan = Plan::new("nanobot")
        .args(["agent", "--config", &format!("{home}/{path}")])
        .key(launch);
    plan.files.push(ConfigFile {
        home_path: path,
        contents: render(&settings(launch, PLAN_HOME_DIR, true)),
    });
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .snippet(
            "~/.arc/nanobot/config.json",
            "json",
            render(&settings(launch, ".arc/nanobot", false)),
        )
        .snippet(
            "Run",
            "bash",
            format!("export {KEY_VAR}=<your key>\nnanobot agent --config ~/.arc/nanobot/config.json"),
        )
        .note("nanobot runs commands with your permissions. Run it in a container or a VM for code that you do not trust.")
        .note("`arc nanobot` keeps its own settings and sessions under `~/.config/arc/nanobot`, so your `~/.nanobot` stays as it is.")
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
            effort: Some("high"),
            context_tokens: Some(64_000),
            ..Launch::default()
        }
    }

    #[test]
    fn the_plan_names_its_own_config_with_the_cap_and_no_key() {
        let plan = TOOL.plan(&launch()).expect("nanobot has a plan");
        assert_eq!(plan.program, "nanobot");
        assert_eq!(plan.args[..2], ["agent", "--config"]);
        assert!(plan.args[2].ends_with("/.config/arc/nanobot/config.json"));
        assert_eq!(plan.env.get(KEY_VAR), Some("sk-architect-test"));
        let file = &plan.files[0];
        assert_eq!(file.home_path, format!("{PLAN_HOME_DIR}/config.json"));
        assert!(!file.contents.contains("sk-architect-test"));
        let config: Value = serde_json::from_str(&file.contents).unwrap();
        let defaults = &config["agents"]["defaults"];
        assert_eq!(defaults["modelPreset"], "m");
        assert_eq!(defaults["dream"]["enabled"], false);
        assert_eq!(
            config["modelPresets"]["m"],
            json!({
                "provider": "custom",
                "model": "m",
                "maxTokens": DEFAULT_OUTPUT_TOKENS,
                "contextWindowTokens": 64_000,
                "reasoningEffort": "high",
            })
        );
        let provider = &config["providers"]["custom"];
        assert_eq!(provider["apiBase"], "https://x.test/v1");
        assert_eq!(provider["apiKey"], "${ARCHITECT_API_KEY}");
        let headers = &provider["extraHeaders"];
        assert_eq!(headers["X-Title"], "nanobot");
        assert_eq!(headers["x-architect-cap-usd"], "0.50");
        assert_eq!(headers[VIA_HEADER], VIA_VALUE);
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
