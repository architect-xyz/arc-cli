//! This file holds the setup guide for OpenClaw and the plan that starts it.

use super::super::{Caps, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool};

pub static TOOL: Tool = Tool {
    id: "openclaw",
    name: "OpenClaw",
    aliases: &[],
    kind: Kind::LaunchAfterSetup,
    dialect: Dialect::OpenAi,
    program: Some("openclaw"),
    caps: Caps::NONE,
    plan: Some(plan),
    guide,
};

/// The provider plugin that the setup installs, at one reviewed version.
const PLUGIN: &str = "clawhub:@architect-xyz/openclaw-liquid-inference@0.1.3";

/// The URL that the plugin has built in. For another exchange, the setup
/// writes the URL to the plugin config.
const PLUGIN_BASE_URL: &str = "https://router.inference.ai.exchange/v1";

/// `openclaw chat` uses the default model that the setup wrote.
fn plan(launch: &Launch<'_>) -> Plan {
    Plan::new("openclaw").args(["chat"]).key(launch)
}

/// The plugin holds the exchange URL, the client label and a cap of $1.00 on
/// each request. The setup writes to the plugin config only what differs.
fn guide(launch: &Launch<'_>) -> Guide {
    let mut config = String::new();
    if launch.v1() != PLUGIN_BASE_URL {
        config.push_str(&format!(
            "openclaw config set plugins.entries.liquid.config.baseUrl '\"{}\"' --strict-json &&\n",
            launch.v1()
        ));
    }
    if let Some(cap) = launch.cap_usd {
        config.push_str(&format!(
            "openclaw config set plugins.entries.liquid.config.capUsd {} --strict-json &&\n",
            super::super::cap_text(cap)
        ));
    }
    Guide::default()
        .snippet(
            "Set up (one time)",
            "bash",
            format!(
                "export {KEY_VAR}=<your key>\nopenclaw plugins install {PLUGIN} --accept-capabilities &&\n{config}printf '%s\\n' \"${KEY_VAR}\" | openclaw models auth paste-api-key --provider liquid --agent main &&\nopenclaw config set agents.defaults.model.primary \"liquid/{}\"",
                launch.model
            ),
        )
        .snippet("Run", "bash", "openclaw chat")
        .note("The setup saves the key in OpenClaw, so a gateway that runs as a service uses it.")
        .note("Run the last command of the setup again to change the model.")
}

#[cfg(test)]
mod tests {}
