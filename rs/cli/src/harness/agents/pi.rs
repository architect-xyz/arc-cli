//! This file holds the setup guide for Pi and the plan that starts it.

use super::super::{Caps, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool};

pub static TOOL: Tool = Tool {
    id: "pi",
    name: "Pi",
    aliases: &[],
    kind: Kind::LaunchAfterSetup,
    dialect: Dialect::OpenAi,
    program: Some("pi"),
    caps: Caps {
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

fn plan(launch: &Launch<'_>) -> Plan {
    Plan::new("pi")
        .args(["--model".to_string(), format!("architect/{}", launch.model)])
        .key(launch)
}

/// A JSON string, which is also a jq string.
fn json_string(value: &str) -> String {
    serde_json::Value::from(value).to_string()
}

/// Pi keeps providers in `~/.pi/agent/models.json` and does not read the
/// model list itself. This merges the text models of the live list into that
/// file and keeps the user's other providers. Pi sends every model to the chat
/// endpoint, so an image, speech or video model in its picker only fails. The file holds `$ARCHITECT_API_KEY`, which Pi
/// expands, and not the key.
fn guide(launch: &Launch<'_>) -> Guide {
    let v1 = launch.v1();
    let pairs: Vec<String> = launch
        .purchase_headers()
        .into_iter()
        .map(|(name, value)| format!("{}: {}", json_string(name), json_string(&value)))
        .collect();
    let headers = if pairs.is_empty() {
        String::new()
    } else {
        format!("\n    headers: {{ {} }},", pairs.join(", "))
    };
    let filter = match launch.filter {
        Some(filter) => format!("?kind=text&{filter}"),
        None => "?kind=text".to_string(),
    };
    // The program sits in single quotes in the shell, so a quote in a rule
    // must close and reopen them.
    let headers = headers.replace('\'', "'\\''");
    let configure = format!(
        r#"mkdir -p ~/.pi/agent && touch ~/.pi/agent/models.json
curl -fsSL "{v1}/models{filter}" -H "Authorization: Bearer ${KEY_VAR}" | jq --slurpfile cur ~/.pi/agent/models.json '
  .data as $book | ($cur[0] // {{}}) | .providers.architect = {{
    baseUrl: "{v1}",
    api: "openai-completions",
    apiKey: "${KEY_VAR}",{headers}
    models: [$book[] | (.supported_parameters // []) as $p | {{
      id,
      contextWindow: (.max_input_tokens // 128000),
      maxTokens: (.max_tokens // 16384),
      reasoning: ($p | index("reasoning.effort") != null),
      input: (if ($p | index("input.image")) then ["text", "image"] else ["text"] end)
    }}]
  }}' > ~/.pi/agent/models.json.new && mv ~/.pi/agent/models.json.new ~/.pi/agent/models.json"#
    );
    Guide::default()
        .snippet(
            "Set up (one time, needs jq)",
            "bash",
            format!("export {KEY_VAR}=<your key>\n{configure}"),
        )
        .snippet(
            "Run",
            "bash",
            format!("pi --model architect/{}", launch.model),
        )
        .note(
            "Pi asks for 16,384 output tokens by default; the setup writes each model's own limit.",
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(launch: &Launch<'_>) -> String {
        guide(launch).snippets[0].code.clone()
    }

    #[test]
    fn the_setup_reads_only_text_models() {
        let mut launch = Launch {
            base_url: "https://x.test",
            model: "architect.auto",
            ..Launch::default()
        };
        assert!(setup(&launch).contains(r#"curl -fsSL "https://x.test/v1/models?kind=text" "#));
        launch.filter = Some("cost_tier=low");
        assert!(setup(&launch).contains(r#""https://x.test/v1/models?kind=text&cost_tier=low" "#));
    }
}
