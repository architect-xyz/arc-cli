//! This file holds the setup guide for the GitHub Copilot CLI and the plan that starts it.

use super::super::{
    Caps, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool, VIA_HEADER, VIA_VALUE, recipes,
};

pub static TOOL: Tool = Tool {
    id: "copilot-cli",
    name: "GitHub Copilot CLI",
    aliases: &["copilot"],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("copilot"),
    caps: Caps {
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

const HEADERS_VAR: &str = "COPILOT_PROVIDER_HEADERS";

/// A guide joins these with a literal `\n`, which Copilot also splits on, so the export stays one line.
fn headers(launch: &Launch<'_>, plan: bool) -> Vec<String> {
    let purchase = if plan {
        launch.purchase_headers()
    } else {
        launch.purchase_headers_with_default_cap()
    };
    ["X-Title: GitHub Copilot CLI".to_string()]
        .into_iter()
        .chain(plan.then(|| format!("{VIA_HEADER}: {VIA_VALUE}")))
        .chain(
            purchase
                .into_iter()
                .map(|(name, value)| format!("{name}: {value}")),
        )
        .collect()
}

fn variables(launch: &Launch<'_>, token: &str, plan: bool) -> Vec<(String, String)> {
    let mut env = recipes::get(TOOL.id)
        .expect("the copilot-cli recipe is embedded")
        .env(launch, token);
    let separator = if plan { "\n" } else { "\\n" };
    for (name, value) in &mut env {
        if name == HEADERS_VAR {
            *value = headers(launch, plan).join(separator);
        }
    }
    if let Some(tokens) = launch.context_tokens {
        env.push((
            "COPILOT_PROVIDER_MAX_PROMPT_TOKENS".to_string(),
            tokens.to_string(),
        ));
    }
    env
}

fn plan(launch: &Launch<'_>) -> Plan {
    let mut plan = Plan::new("copilot");
    plan.env = variables(launch, launch.api_key, true)
        .into_iter()
        .collect();
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    let exports: String = variables(launch, &Launch::key_ref(), false)
        .iter()
        .map(|(k, v)| format!("export {k}=\"{v}\"\n"))
        .collect();
    Guide::default()
        .snippet(
            "Set up",
            "bash",
            format!("export {KEY_VAR}=<your key>\n{exports}"),
        )
        .snippet("Run", "bash", "copilot")
        .note("Run the setup again to change the model or the cap.")
}

#[cfg(test)]
mod tests {}
