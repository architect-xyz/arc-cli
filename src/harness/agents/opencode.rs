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

/// The variable that holds the config of one run.
const CONFIG_VAR: &str = "OPENCODE_CONFIG_CONTENT";

/// The agents that OpenCode starts as subagents.
const SUBAGENTS: [&str; 2] = ["general", "explore"];

/// OpenCode 1 reads no model list, so the config lists every model that the
/// exchange offers and `/models` shows them. [`read_model_list`] adds the list
/// of the exchange for OpenCode 2. The purchase headers sit on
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
            // OpenCode 2 sends images to a model with no stated modalities.
            let images = card.is_none_or(|card| card.accepts("input.image"));
            let input: &[&str] = if images {
                &["text", "image"]
            } else {
                &["text"]
            };
            entry["modalities"] = json!({ "input": input, "output": ["text"] });
            if images {
                entry["attachment"] = Value::from(true);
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
        .env(CONFIG_VAR, config.to_string());
    plan.env.clear(LEGACY_KEY_VAR);
    plan.env.clear(LEGACY_BASE_URL_VAR);
    plan.files.push(ConfigFile {
        home_path: OPENCODE_INSTRUCTIONS_PATH.to_string(),
        contents: agent_instructions(None),
    });
    plan
}

/// The flag that makes OpenCode 2 run a server of its own.
const STANDALONE: &str = "--standalone";

/// Changes the plan for OpenCode 2 or later. OpenCode 1 keeps the plan as it
/// is, and so does a program that does not state its version.
pub async fn fit_version(plan: &mut Plan, launch: &Launch<'_>, extra: &[String]) {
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
    if is_version_2(&String::from_utf8_lossy(&output.stdout)) {
        read_model_list(plan, launch);
        keep_server_private(plan, extra);
    }
}

/// OpenCode 2 sends every session to one background service, and the service
/// outlives the run that started it. The service keeps the environment of
/// that first run, so it never gets the key of a later run. The key that it
/// holds is revoked when the first run ends, and then every request gets a
/// 401. With `--standalone`, each run has a private server with the key of
/// that run. OpenCode 1 has no service and no such flag. A person who names a
/// server keeps it.
fn keep_server_private(plan: &mut Plan, extra: &[String]) {
    let chose = extra
        .iter()
        .any(|arg| [STANDALONE, "--server"].contains(&arg.split('=').next().unwrap_or(arg)));
    if !chose {
        plan.args.insert(0, STANDALONE.to_string());
    }
}

/// Makes OpenCode 2 read the model list of the exchange, which has the prices
/// and stays current in a long session. Only the `providers` format of
/// OpenCode 2 has `discovery`, and it replaces a `provider` entry of the same
/// name, so the whole entry moves. The models of the plan stay in it: they
/// hold the limits and the chosen names, and OpenCode uses them alone when
/// the exchange does not answer with a list.
fn read_model_list(plan: &mut Plan, launch: &Launch<'_>) {
    let Some(mut config) = plan
        .env
        .get(CONFIG_VAR)
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
    else {
        return;
    };
    let old = config["provider"]["architect"].take();
    let models: serde_json::Map<String, Value> = old["models"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(id, model)| {
            let mut entry = json!({ "name": model["name"], "capabilities": model["modalities"] });
            if let Some(limit) = model.get("limit") {
                entry["limit"] = limit.clone();
            }
            (id.clone(), entry)
        })
        .collect();
    config["providers"] = json!({
        "architect": {
            "name": old["name"],
            "package": "@opencode/ai/providers/openai-compatible",
            "settings": {
                "baseURL": old["options"]["baseURL"],
                "apiKey": old["options"]["apiKey"],
            },
            "headers": old["options"]["headers"],
            "discovery": { "format": "openrouter", "path": list_path(launch.filter) },
            "models": models,
        }
    });
    if let Some(config) = config.as_object_mut() {
        config.remove("provider");
    }
    plan.env.set(CONFIG_VAR, config.to_string());
}

/// The address of the model list, with the saved filters. A coding agent needs
/// tool calls, so the list leaves out a model that does not accept them, as
/// [`Launch::listed_models`] does.
fn list_path(filter: Option<&str>) -> String {
    let mut parts: Vec<String> = filter
        .into_iter()
        .flat_map(|filter| filter.split('&'))
        .map(str::to_string)
        .collect();
    match parts.iter_mut().find(|part| part.starts_with("feature=")) {
        Some(features) => features.push_str(",tools"),
        None => parts.push("feature=tools".to_string()),
    }
    format!("/v1/openrouter/models?{}", parts.join("&"))
}

/// Whether `opencode --version` names version 2 or later. The output is `opencode v2.4.1` or `2.4.1`.
fn is_version_2(version: &str) -> bool {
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

    #[test]
    fn a_server_that_the_person_names_stays() {
        for extra in [["--server=http://x.test"], ["--standalone"]] {
            let mut plan = Plan::new("opencode");
            keep_server_private(&mut plan, &strings(&extra));
            assert!(plan.args.is_empty());
        }
    }

    #[tokio::test]
    async fn a_program_that_cannot_start_keeps_its_plan() {
        let launch = Launch::default();
        let mut plan = plan(&launch);
        plan.program = "program-that-does-not-exist".to_string();
        let before = plan.clone();
        fit_version(&mut plan, &launch, &[]).await;
        assert_eq!(plan, before);
    }

    #[test]
    fn the_model_list_keeps_the_saved_filters_and_needs_tools() {
        for (filter, path) in [
            (None, "/v1/openrouter/models?feature=tools"),
            (
                Some("cost_tier=low&provider=acme"),
                "/v1/openrouter/models?cost_tier=low&provider=acme&feature=tools",
            ),
            (
                Some("feature=input.image&kind=text"),
                "/v1/openrouter/models?feature=input.image,tools&kind=text",
            ),
        ] {
            assert_eq!(list_path(filter), path);
        }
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
            serde_json::from_str(plan.env.get("OPENCODE_CONFIG_CONTENT").unwrap()).unwrap();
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
