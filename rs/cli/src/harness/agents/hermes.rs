//! This file holds the setup guide for Hermes Agent and the plan that starts it.

use super::super::{BASE_URL_VAR, Caps, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool};

pub static TOOL: Tool = Tool {
    id: "hermes-agent",
    name: "Hermes Agent",
    aliases: &["hermes"],
    kind: Kind::LaunchAfterSetup,
    dialect: Dialect::OpenAi,
    program: Some("hermes"),
    caps: Caps {
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// The URL that the provider plugin has built in. For another exchange, the
/// plugin reads `ARCHITECT_BASE_URL`.
const PLUGIN_BASE_URL: &str = "https://router.inference.ai.exchange/v1";

/// The plugin gives `ARCHITECT_BASE_URL` to its OpenAI client, so the value
/// must end in `/v1`. `arc` itself reads the value with or without `/v1`.
fn plan(launch: &Launch<'_>) -> Plan {
    let mut plan = Plan::new("hermes").key(launch);
    for (name, value) in &mut plan.env {
        if name == BASE_URL_VAR {
            *value = launch.v1();
        }
    }
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    let other_exchange = if launch.v1() == PLUGIN_BASE_URL {
        String::new()
    } else {
        format!("export {BASE_URL_VAR}=\"{}\"\n", launch.v1())
    };
    Guide::default()
        .snippet(
            "Set up (one time)",
            "bash",
            format!(
                "{other_exchange}export {KEY_VAR}=<your key>\nhermes plugins install architect-xyz/hermes-liquid-inference --ref 8667e5284836fcef447ef8f43865e88edbaf8ab3 --enable &&\nhermes config set model.provider architect &&\nhermes config set model.default \"{}\"",
                launch.model
            ),
        )
        .snippet("Run", "bash", "hermes")
        .note("`arc hermes` sets the model through the plugin's default, so run the setup again to change it.")
}

#[cfg(test)]
mod tests {}
