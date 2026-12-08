//! This file holds the setup guide for Factory Droid and the plan that starts it.

use super::super::{
    Caps, DEFAULT_OUTPUT_TOKENS, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool,
};
use crate::models::OUTPUT_CEILING;

pub static TOOL: Tool = Tool {
    id: "factory-droid",
    name: "Factory Droid",
    aliases: &["droid", "factory"],
    kind: Kind::LaunchAfterSetup,
    dialect: Dialect::OpenAi,
    program: Some("droid"),
    caps: Caps {
        resume: Some(&["--resume"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

fn plan(launch: &Launch<'_>) -> Plan {
    Plan::new("droid").key(launch)
}

/// A JSON string, which is also a jq string.
fn json_string(value: &str) -> String {
    serde_json::Value::from(value).to_string()
}

/// Droid keeps custom models in `customModels` in `~/.factory/settings.json`,
/// next to the other settings of the person, and does not read the model list
/// itself. This replaces only the entries whose name starts with `Architect Inference: `.
/// The file holds `${ARCHITECT_API_KEY}`, which Droid expands, and not the key.
/// Droid sends `maxOutputTokens` on each request, so each model takes the
/// limit of its card, at most [`OUTPUT_CEILING`], as the other tools do.
fn guide(launch: &Launch<'_>) -> Guide {
    let v1 = launch.v1();
    let mut headers = vec![format!("\"X-Title\": {}", json_string("Factory Droid"))];
    headers.extend(
        launch
            .purchase_headers()
            .into_iter()
            .map(|(name, value)| format!("{}: {}", json_string(name), json_string(&value))),
    );
    let headers = headers.join(", ").replace('\'', "'\\''");
    let filter = match launch.filter {
        Some(filter) => format!("?kind=text&{filter}"),
        None => "?kind=text".to_string(),
    };
    let configure = format!(
        r#"mkdir -p ~/.factory && touch ~/.factory/settings.json
curl -fsSL "{v1}/models{filter}" -H "Authorization: Bearer ${KEY_VAR}" | jq --slurpfile cur ~/.factory/settings.json '
  .data as $book | ($cur[0] // {{}}) | .customModels = (
    [(.customModels // [])[] | select((.displayName // "") | startswith("Architect Inference: ") | not)] +
    [$book[] | {{
      model: .id,
      displayName: ("Architect Inference: " + .id),
      baseUrl: "{v1}",
      apiKey: "${{{KEY_VAR}}}",
      provider: "generic-chat-completion-api",
      maxOutputTokens: ([.max_tokens // {DEFAULT_OUTPUT_TOKENS}, {OUTPUT_CEILING}] | min),
      noImageSupport: ((.supported_parameters // []) | index("input.image") == null),
      extraHeaders: {{ {headers} }}
    }}]
  )' > ~/.factory/settings.json.new && mv ~/.factory/settings.json.new ~/.factory/settings.json"#
    );
    Guide::default()
        .snippet(
            "Set up (one time, needs jq)",
            "bash",
            format!("export {KEY_VAR}=<your key>\n{configure}"),
        )
        .snippet("Run", "bash", "droid".to_string())
        .note(&format!(
            "Droid asks you to sign in to Factory first. Then run /model and pick \"Architect Inference: {}\".",
            launch.model
        ))
}

#[cfg(test)]
mod tests {}
