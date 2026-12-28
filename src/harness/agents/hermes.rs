//! This file holds the setup guide for Hermes Agent and the plan that starts it.

use super::super::{
    BASE_URL_VAR, Caps, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, REASONING_FALLBACK_HEADER,
    Tool,
};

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
    plan.env.set(BASE_URL_VAR, launch.v1());
    plan
}

/// The plugin sends the client label and a cap. `model.default_headers` adds
/// the consent for another reasoning level, because Hermes Agent sends a level
/// that the person did not choose.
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
                "{other_exchange}export {KEY_VAR}=<your key>\nhermes plugins install architect-xyz/hermes-liquid-inference --ref 8667e5284836fcef447ef8f43865e88edbaf8ab3 --enable &&\nhermes config set model.provider architect &&\nhermes config set model.default \"{}\" &&\nhermes config set model.default_headers.{REASONING_FALLBACK_HEADER} {}",
                launch.model,
                launch.reasoning_fallback()
            ),
        )
        .snippet("Run", "bash", "hermes")
        .note("`arc hermes` sets the model through the plugin's default, so run the setup again to change it.")
}

#[cfg(test)]
mod tests {}
