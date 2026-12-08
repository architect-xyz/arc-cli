//! This file holds the setup guide for Cline and the plan that starts it.

use super::super::{
    Caps, DEFAULT_OUTPUT_TOKENS, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool, shell_quote,
};
use serde_json::json;

pub static TOOL: Tool = Tool {
    id: "cline",
    name: "Cline",
    aliases: &[],
    kind: Kind::LaunchAfterSetup,
    dialect: Dialect::OpenAi,
    program: Some("cline"),
    caps: Caps {
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

fn plan(launch: &Launch<'_>) -> Plan {
    Plan::new("cline")
        .args(["--provider", "openai-compatible", "--model", launch.model])
        .key(launch)
}

fn guide(launch: &Launch<'_>) -> Guide {
    let v1 = launch.v1();
    let purchase = launch.purchase_headers();
    let mut guide = Guide::default()
        .field("Provider", "OpenAI Compatible")
        .field("Base URL", v1.clone())
        .key_field()
        .field("Model ID", launch.model)
        .field("Custom header: X-Title", "Cline");
    for (name, value) in &purchase {
        guide = guide.field(&format!("Custom header: {name}"), value.clone());
    }
    let extra_json: String = purchase
        .iter()
        .map(|(name, value)| format!(", {}: {}", json!(name), json!(value)))
        .collect();
    let headers_json = format!(r#"{{"X-Title": "Cline"{extra_json}}}"#);
    let output = launch.output_tokens.unwrap_or(DEFAULT_OUTPUT_TOKENS);
    let configure = format!(
        r#"set -e
umask 077
cline_settings="$HOME/.cline/data/settings/providers.json"
cline auth --provider openai-compatible --apikey "${KEY_VAR}" --modelid '{model}' --baseurl '{v1}'
jq --argjson extra {headers} '.providers["openai-compatible"].settings |= (.maxTokens = {output} | .headers = ((.headers // {{}}) + $extra))' "$cline_settings" > "$cline_settings.new" && mv "$cline_settings.new" "$cline_settings""#,
        model = launch.model,
        headers = shell_quote(&headers_json),
    );
    guide
        .snippet(
            "Set up the CLI (one time, needs jq)",
            "bash",
            format!("export {KEY_VAR}=<your key>\n{configure}"),
        )
        .snippet(
            "Run the CLI",
            "bash",
            format!(
                "cline --provider openai-compatible --model '{}'",
                launch.model
            ),
        )
}

#[cfg(test)]
mod tests {}
