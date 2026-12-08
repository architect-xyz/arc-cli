//! This file holds the setup guide for OpenCode and the plan that starts it.

use super::super::{
    BASE_URL_VAR, Caps, ConfigFile, DEFAULT_OUTPUT_TOKENS, Dialect, Guide, KEY_VAR, Kind,
    LEGACY_BASE_URL_VAR, LEGACY_KEY_VAR, Launch, OPENCODE_INSTRUCTIONS_PATH, Plan, Tool,
    VIA_HEADER, VIA_VALUE, agent_instructions,
};
use serde_json::{Value, json};

pub static TOOL: Tool = Tool {
    id: "opencode",
    name: "OpenCode",
    aliases: &[],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("opencode"),
    caps: Caps {
        catalog: true,
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// The agents that OpenCode starts as subagents.
const SUBAGENTS: [&str; 2] = ["general", "explore"];

/// OpenCode does not read `/v1/models`, so the config lists every model that
/// the exchange offers and `/models` shows them. The purchase headers sit on
/// the provider, so a model that a person picks later buys under the same
/// cap and rules as the model that started the session. The key stays an
/// environment reference. A separate subagent model also runs the small
/// calls, such as session titles.
fn config(launch: &Launch<'_>, via: bool) -> Value {
    let mut headers = serde_json::Map::new();
    headers.insert("X-Title".into(), Value::from("OpenCode"));
    if via {
        headers.insert(VIA_HEADER.into(), Value::from(VIA_VALUE));
    }
    for (name, value) in launch.purchase_headers() {
        headers.insert(name.into(), Value::from(value));
    }
    let models: serde_json::Map<String, Value> = launch
        .listed_models()
        .into_iter()
        .map(|(id, card)| {
            let name = if id == "architect.auto" {
                "Architect Auto"
            } else {
                id
            };
            let mut entry = json!({ "name": name });
            if card.is_none_or(|card| card.accepts("input.image")) {
                entry["attachment"] = Value::from(true);
                entry["modalities"] = json!({ "input": ["text", "image"], "output": ["text"] });
            }
            if let Some(window) = card.and_then(|card| card.window()) {
                let output = card
                    .and_then(|card| card.output_limit())
                    .or(launch.output_tokens)
                    .unwrap_or(DEFAULT_OUTPUT_TOKENS);
                entry["limit"] = json!({ "context": window, "output": output });
            }
            (id.to_string(), entry)
        })
        .collect();
    let mut config = json!({
        "$schema": "https://opencode.ai/config.json",
        "provider": {
            "architect": {
                "npm": "@ai-sdk/openai-compatible",
                "name": "Architect Inference",
                "options": {
                    "baseURL": launch.v1(),
                    "apiKey": format!("{{env:{KEY_VAR}}}"),
                    "headers": headers,
                },
                "models": models,
            }
        }
    });
    if let Some(subagent) = launch.subagent_model.filter(|s| *s != launch.model) {
        let model = format!("architect/{subagent}");
        config["small_model"] = Value::from(model.clone());
        config["agent"] = SUBAGENTS
            .iter()
            .map(|agent| (agent.to_string(), json!({ "model": model })))
            .collect();
    }
    config
}

/// OpenCode turns on a provider of its models.dev list when the variable of
/// that provider is set. The list still holds a provider `liquid` that reads
/// `LIQUID_API_KEY`, so the plan removes an inherited copy, or the model
/// picker shows a second, old "Liquid Auto".
///
/// `OPENCODE_CONFIG_CONTENT` overrides the project and global config at run
/// time, so no file of the user changes. The `model` key picks the model that
/// the session starts on, because newer OpenCode releases have no `--model`
/// flag. The `instructions` key adds the rules about the key, from a file that
/// this crate writes under its own directory. OpenCode resolves `~/` from the
/// home directory and skips a file that is missing.
fn plan(launch: &Launch<'_>) -> Plan {
    let mut config = config(launch, true);
    config["model"] = Value::from(format!("architect/{}", launch.model));
    config["instructions"] = json!([format!("~/{OPENCODE_INSTRUCTIONS_PATH}")]);
    if launch.add_mcp {
        config["mcp"] = json!({
            crate::commands::mcp::SERVER: {
                "type": "remote",
                "url": crate::commands::mcp::mcp_url(launch.base_url),
                "headers": { "Authorization": format!("Bearer {{env:{KEY_VAR}}}") },
                "enabled": true,
            }
        });
    }
    let mut plan = Plan::new("opencode")
        .env(KEY_VAR, launch.api_key)
        .env(BASE_URL_VAR, launch.base_url)
        .env("OPENCODE_CONFIG_CONTENT", config.to_string());
    plan.remove_env = vec![LEGACY_KEY_VAR.to_string(), LEGACY_BASE_URL_VAR.to_string()];
    plan.files.push(ConfigFile {
        home_path: OPENCODE_INSTRUCTIONS_PATH.to_string(),
        contents: agent_instructions(None),
    });
    plan
}

/// The flag that makes OpenCode 2 run a server of its own.
const STANDALONE: &str = "--standalone";

/// OpenCode 2 sends every session to one background service, and the service
/// outlives the run that started it. The service keeps the environment of
/// that first run, so it never gets the key of a later run. The key that it
/// holds is revoked when the first run ends, and then every request gets a
/// 401. With `--standalone`, each run has a private server with the key of
/// that run. OpenCode 1 has no service and no such flag, so the plan adds the
/// flag only for version 2 or later. A person who names a server keeps it.
pub async fn keep_server_private(plan: &mut Plan, extra: &[String]) {
    let chose = extra
        .iter()
        .any(|arg| [STANDALONE, "--server"].contains(&arg.split('=').next().unwrap_or(arg)));
    if chose {
        return;
    }
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        tokio::process::Command::new(&plan.program)
            .arg("--version")
            .output(),
    )
    .await;
    let Ok(Ok(output)) = output else {
        return;
    };
    if has_service(&String::from_utf8_lossy(&output.stdout)) {
        plan.args.insert(0, STANDALONE.to_string());
    }
}

/// Whether `opencode --version` names version 2 or later, which runs a
/// background service. The output is `opencode v2.4.1` or `2.4.1`.
fn has_service(version: &str) -> bool {
    version
        .split_whitespace()
        .last()
        .map(|word| word.trim_start_matches('v'))
        .and_then(|word| word.split('.').next())
        .and_then(|major| major.parse::<u32>().ok())
        .is_some_and(|major| major >= 2)
}

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .snippet(
            "~/.config/opencode/opencode.json",
            "json",
            serde_json::to_string_pretty(&config(launch, false)).unwrap_or_default(),
        )
        .snippet(
            "Run",
            "bash",
            format!("export {KEY_VAR}=<your key>\nopencode"),
        )
        .note("Merge the `arc` provider into your file; keep your other providers.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_server_that_the_person_names_stays() {
        for extra in [["--server=http://x.test"], ["--standalone"]] {
            let mut plan = Plan::new("program-that-does-not-exist");
            keep_server_private(&mut plan, &strings(&extra)).await;
            assert!(plan.args.is_empty());
        }
    }

    #[tokio::test]
    async fn a_program_that_cannot_start_gets_no_flag() {
        let mut plan = Plan::new("program-that-does-not-exist");
        keep_server_private(&mut plan, &[]).await;
        assert!(plan.args.is_empty());
    }

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn the_session_gets_the_mcp_server_with_the_key_as_a_reference() {
        let launch = Launch {
            base_url: "https://x.test",
            api_key: "sk-secret",
            model: "architect.auto",
            add_mcp: true,
            ..Launch::default()
        };
        let plan = plan(&launch);
        let config: Value =
            serde_json::from_str(plan.env_value("OPENCODE_CONFIG_CONTENT").unwrap()).unwrap();
        assert_eq!(
            config["mcp"],
            json!({
                "architect": {
                    "type": "remote",
                    "url": "https://x.test/mcp",
                    "headers": { "Authorization": "Bearer {env:ARCHITECT_API_KEY}" },
                    "enabled": true,
                }
            })
        );
        assert!(!config.to_string().contains("sk-secret"));
    }
}
