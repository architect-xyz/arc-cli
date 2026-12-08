//! This file holds the setup guide for Oh My Pi and the plan that starts it.

use super::super::{
    Caps, ConfigFile, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool, VIA_HEADER, VIA_VALUE,
};
use serde_json::json;

pub static TOOL: Tool = Tool {
    id: "omp",
    name: "Oh My Pi",
    aliases: &["oh-my-pi"],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("omp"),
    caps: Caps {
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

const PROFILE_FILE: &str = ".omp/profiles/architect/agent/models.yml";

/// The file belongs to the `arc` profile, which only this setup uses. It
/// names the key variable and never holds the key.
///
/// Oh My Pi refuses a `--model` that its list does not hold, and `/v1/models`
/// does not list a name with a suffix such as `:web`. So the file declares the
/// chosen model, and discovery adds the others.
fn models_yml(launch: &Launch<'_>, via: bool) -> String {
    let via = via
        .then(|| (VIA_HEADER, VIA_VALUE.to_string()))
        .into_iter()
        .chain(launch.purchase_headers());
    let headers: String = via
        .map(|(name, value)| format!("\n      {name}: {}", json!(value)))
        .collect();
    let limits: String = [
        ("contextWindow", launch.context_tokens),
        ("maxTokens", launch.output_tokens),
    ]
    .into_iter()
    .filter_map(|(field, value)| Some(format!("\n        {field}: {}", value?)))
    .collect();
    format!(
        "providers:\n  architect:\n    baseUrl: \"{}\"\n    api: openai-completions\n    apiKey: {KEY_VAR}\n    auth: apiKey\n    authHeader: true\n    headers:\n      X-Title: Oh My Pi{headers}\n    models:\n      - id: {}{limits}\n    discovery:\n      type: openai-models-list\n",
        launch.v1(),
        json!(launch.model),
    )
}

fn plan(launch: &Launch<'_>) -> Plan {
    let mut plan = Plan::new("omp")
        .args([
            "--profile".to_string(),
            "architect".to_string(),
            "--model".to_string(),
            format!("architect/{}", launch.model),
        ])
        .key(launch);
    plan.files.push(ConfigFile {
        home_path: PROFILE_FILE.to_string(),
        contents: models_yml(launch, true),
    });
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .snippet(&format!("~/{PROFILE_FILE}"), "yaml", models_yml(launch, false))
        .snippet(
            "Run",
            "bash",
            format!("mkdir -p ~/.omp/profiles/architect/agent\nexport {KEY_VAR}=<your key>\nomp --profile architect --model architect/{}", launch.model),
        )
}

#[cfg(test)]
mod tests {}
