//! This file holds the setup guide for OpenHands CLI and the plan that starts it.

use super::super::super::{
    Caps, DEFAULT_OUTPUT_TOKENS, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool, recipes,
};
use serde_json::json;

pub static TOOL: Tool = Tool {
    id: "openhands-cli",
    name: "OpenHands CLI",
    aliases: &["openhands"],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("openhands"),
    caps: Caps {
        resume: Some(&["--resume", "--last"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// `--override-with-envs` makes OpenHands take its LLM from the environment.
/// Its settings file can carry the cap header (see the guide), so a run from
/// the environment alone sends no cap.
fn plan(launch: &Launch<'_>) -> Plan {
    let mut plan = Plan::new("openhands").args(["--override-with-envs"]);
    plan.env = recipes::get(TOOL.id)
        .expect("the openhands-cli recipe is embedded")
        .env(launch, launch.api_key)
        .into_iter()
        .collect();
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    let key = Launch::key_ref();
    let extra: String = launch
        .purchase_headers_with_default_cap()
        .iter()
        .map(|(name, value)| format!(", {}: {}", json!(name), json!(value)))
        .collect();
    let output = launch.output_tokens.unwrap_or(DEFAULT_OUTPUT_TOKENS);
    let configure = format!(
        r#"python3 - <<'PY'
import json
from pathlib import Path

path = Path.home() / ".openhands" / "agent_settings.json"
settings = json.loads(path.read_text()) if path.exists() else {{}}
llm = settings.setdefault("llm", {{}})
llm.update({{
    "model": "openai/{model}",
    "base_url": "{v1}",
    "api_key": "env-overrides-key",
    "max_output_tokens": {output},
    "native_tool_calling": True,
    "reasoning_effort": None,
}})
headers = llm.get("extra_headers") or {{}}
headers.update({{"X-Title": "OpenHands CLI"{extra}}})
llm["extra_headers"] = headers
path.parent.mkdir(parents=True, exist_ok=True)
path.write_text(json.dumps(settings, indent=2) + "\n")
PY"#,
        model = launch.model,
        v1 = launch.v1(),
    );
    Guide::default()
        .snippet(
            "Environment",
            "bash",
            format!(
                "export {KEY_VAR}=<your key>\nexport LLM_API_KEY=\"{key}\"\nexport LLM_MODEL=\"openai/{}\"\nexport LLM_BASE_URL=\"{}\"\nopenhands --override-with-envs",
                launch.model,
                launch.v1()
            ),
        )
        .snippet("Send the cap and your rules with every request (one time)", "bash", configure)
}

#[cfg(test)]
mod tests {}
