//! This file holds the setup guide for Goose and the plan that starts it.

use super::super::{
    Caps, ConfigFile, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool, VIA_HEADER, VIA_VALUE,
};
use serde_json::{Map, Value, json};

pub static TOOL: Tool = Tool {
    id: "goose",
    name: "Goose",
    aliases: &[],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("goose"),
    caps: Caps {
        resume: Some(&["--resume"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

const PROVIDER_FILE: &str = ".config/goose/custom_providers/custom_architect.json";

/// Goose wants the full chat-completions URL here. The file names the key
/// variable and never holds the key.
fn provider(launch: &Launch<'_>, via: bool) -> String {
    let mut headers = Map::new();
    headers.insert("X-Title".into(), Value::from("Goose"));
    if via {
        headers.insert(VIA_HEADER.into(), Value::from(VIA_VALUE));
    }
    for (name, value) in launch.purchase_headers() {
        headers.insert(name.into(), Value::from(value));
    }
    let provider = json!({
        "name": "custom_architect",
        "engine": "openai",
        "display_name": "Architect Inference",
        "api_key_env": KEY_VAR,
        "base_url": format!("{}/chat/completions", launch.v1()),
        "models": [{ "name": launch.model, "context_limit": 128_000 }],
        "headers": headers,
        "supports_streaming": true,
        "requires_auth": true,
        "dynamic_models": true,
    });
    serde_json::to_string_pretty(&provider).unwrap_or_default()
}

fn session_options(launch: &Launch<'_>) -> Vec<String> {
    [
        "--provider",
        "custom_architect",
        "--model",
        launch.model,
        "--no-profile",
        "--with-builtin",
        "developer",
    ]
    .map(String::from)
    .to_vec()
}

fn plan(launch: &Launch<'_>) -> Plan {
    let mut plan = Plan::new("goose")
        .args(
            ["session".to_string()]
                .into_iter()
                .chain(session_options(launch)),
        )
        .key(launch);
    plan.files.push(ConfigFile {
        home_path: PROVIDER_FILE.to_string(),
        contents: provider(launch, true),
    });
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .snippet(
            &format!("~/{PROVIDER_FILE}"),
            "json",
            provider(launch, false),
        )
        .snippet(
            "Run",
            "bash",
            format!(
                "export {KEY_VAR}=<your key>\ngoose session {}",
                session_options(launch).join(" ")
            ),
        )
}

#[cfg(test)]
mod tests {}
