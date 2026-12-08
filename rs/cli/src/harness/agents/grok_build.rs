//! This file holds the setup guide for Grok Build, xAI's coding agent, and the plan that starts it.
//!
//! Grok Build reads a custom model from `config.toml` under its home folder. The
//! plan points `GROK_HOME` at a folder of its own, so the person's `~/.grok`
//! and xAI sign-in stay as they are. The model sends the headers of the entry
//! as they are, and its user agent is `grok-shell/<release>`, so the exchange
//! names the client without a title.

use super::super::{
    Caps, ConfigFile, DEFAULT_OUTPUT_TOKENS, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool,
    VIA_HEADER, VIA_VALUE, recipes,
};
use serde_json::json;

pub static TOOL: Tool = Tool {
    id: "grok-build",
    name: "Grok Build",
    aliases: &["grok"],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("grok"),
    caps: Caps {
        catalog: true,
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

const HOME_DIR: &str = ".arc/grok";
const CONFIG_FILE: &str = ".arc/grok/config.toml";

/// The input window to assume when the exchange does not state one.
const DEFAULT_CONTEXT_TOKENS: u64 = 128_000;

/// The headers of the model. A guide shows the cap that the recipe has. A plan
/// also names the `arc` command as the way in.
fn headers(launch: &Launch<'_>, plan: bool) -> Vec<(String, String)> {
    let purchase = if plan {
        launch.purchase_headers()
    } else {
        launch.purchase_headers_with_default_cap()
    };
    plan.then(|| (VIA_HEADER.to_string(), VIA_VALUE.to_string()))
        .into_iter()
        .chain(
            purchase
                .into_iter()
                .map(|(name, value)| (name.to_string(), value)),
        )
        .collect()
}

/// The settings file, in TOML. JSON strings are TOML basic strings, so `json!`
/// quotes each value.
fn config(launch: &Launch<'_>, plan: bool) -> String {
    let model = json!(launch.model);
    let url = json!(launch.v1());
    let window = launch.context_tokens.unwrap_or(DEFAULT_CONTEXT_TOKENS);
    let output = launch.output_tokens.unwrap_or(DEFAULT_OUTPUT_TOKENS);
    let headers = headers(launch, plan)
        .iter()
        .map(|(name, value)| format!("{} = {}", json!(name), json!(value)))
        .collect::<Vec<_>>()
        .join(", ");
    let others: String = launch
        .listed_models()
        .into_iter()
        .filter(|(id, _)| *id != launch.model)
        .map(|(id, card)| {
            let window = card
                .and_then(|card| card.window())
                .unwrap_or(DEFAULT_CONTEXT_TOKENS);
            let output = card
                .and_then(|card| card.output_limit())
                .unwrap_or(DEFAULT_OUTPUT_TOKENS);
            format!(
                "\n[model.{key}]\nmodel = {id}\nname = {id}\nbase_url = {url}\nenv_key = \"{KEY_VAR}\"\napi_backend = \"chat_completions\"\ncontext_window = {window}\nmax_completion_tokens = {output}\nextra_headers = {{ {headers} }}\n",
                key = json!(id),
                id = json!(id),
            )
        })
        .collect();
    format!(
        "[models]\ndefault = \"architect\"\nsession_summary = \"architect\"\n\n[model.architect]\nmodel = {model}\nname = \"Architect Inference\"\nbase_url = {url}\nenv_key = \"{KEY_VAR}\"\napi_backend = \"chat_completions\"\ncontext_window = {window}\nmax_completion_tokens = {output}\nextra_headers = {{ {headers} }}\n{others}"
    )
}

fn plan(launch: &Launch<'_>) -> Plan {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut plan = Plan::new("grok").key(launch);
    plan.env
        .push(("GROK_HOME".to_string(), format!("{home}/{HOME_DIR}")));
    plan.files.push(ConfigFile {
        home_path: CONFIG_FILE.to_string(),
        contents: config(launch, true),
    });
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    let home = recipes::get(TOOL.id)
        .expect("the grok-build recipe is embedded")
        .env(launch, &Launch::key_ref())
        .into_iter()
        .find(|(name, _)| name == "GROK_HOME")
        .map(|(_, value)| value)
        .unwrap_or_default();
    Guide::default()
        .snippet(
            "Set up",
            "bash",
            format!("export {KEY_VAR}=<your key>\nexport GROK_HOME=\"{home}\"\nmkdir -p \"$GROK_HOME\""),
        )
        .snippet(&format!("~/{CONFIG_FILE}"), "toml", config(launch, false))
        .snippet("Run", "bash", "grok")
        .note("Grok Build needs no xAI sign-in for these requests. `GROK_HOME` keeps this setup apart from your own `~/.grok`.")
}

#[cfg(test)]
mod tests {}
