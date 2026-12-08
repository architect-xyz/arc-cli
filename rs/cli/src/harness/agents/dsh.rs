//! This file holds the setup guide for DeepSeek Harness and the plan that starts it.
//!
//! The patch adds the exchange as a custom provider on the `llm-pi-ai` route,
//! which is the way DeepSeek Harness documents for any other endpoint. That
//! route sends the headers of the provider and none of the DeepSeek-only
//! fields. `cacheRetention: long` makes it send the session as
//! `prompt_cache_key`, which the router uses to name the conversation. The
//! route cannot send the `x-session-id` header for a custom provider.

use super::super::{
    Caps, ConfigFile, DEFAULT_OUTPUT_TOKENS, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool,
    VIA_HEADER, VIA_VALUE,
};
use serde_json::json;

pub static TOOL: Tool = Tool {
    id: "deepseek-harness",
    name: "DeepSeek Harness",
    aliases: &["dsh", "deepseek"],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("dsh"),
    caps: Caps {
        model_filter: true,
        catalog: true,
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

const PATCH_FILE: &str = ".arc/dsh.patch.yml";

/// The input window to assume when the exchange does not state one.
const DEFAULT_CONTEXT_TOKENS: u64 = 128_000;

/// The search backend calls DeepSeek's own API with `DEEPSEEK_API_KEY`. It does
/// not work with the exchange, and a person who exported a DeepSeek key would
/// send it to DeepSeek on a search. The fetch tool reads pages over plain HTTP,
/// so it stays.
const WEB_SEARCH_OFF: &str =
    "- {id: web-search-deepseek, disabled: true}\n- id: tool-web\n  config:\n    search: false\n";

/// The headers of the provider. A guide shows the cap that the recipe has. A
/// plan also names the `arc` command as the way in.
fn headers(launch: &Launch<'_>, plan: bool) -> Vec<(String, String)> {
    let purchase = if plan {
        launch.purchase_headers()
    } else {
        launch.purchase_headers_with_default_cap()
    };
    [("X-Title".to_string(), "DeepSeek Harness".to_string())]
        .into_iter()
        .chain(plan.then(|| (VIA_HEADER.to_string(), VIA_VALUE.to_string())))
        .chain(
            purchase
                .into_iter()
                .map(|(name, value)| (name.to_string(), value)),
        )
        .collect()
}

/// The `models` entries of the provider. The default model comes first, and
/// then each other name of the catalog once. DeepSeek Harness lists only the
/// models that the patch declares. It needs tool calls, so a name that does
/// not accept them is left out, unless it is the default model that the
/// person chose. Each entry states the window and the image input of its own
/// name, and a name with no card keeps the provider's defaults.
fn model_entries(launch: &Launch<'_>) -> String {
    let card = |id: &str| launch.catalog.iter().find(|card| card.id == id);
    let others = launch
        .catalog
        .iter()
        .filter(|card| card.id != launch.model && card.accepts("tools"))
        .map(|card| card.id.as_str());
    std::iter::once(launch.model)
        .chain(others)
        .map(|id| {
            let card = card(id);
            let window = card
                .and_then(|card| card.window())
                .map(|window| format!("            contextWindow: {window}\n"))
                .unwrap_or_default();
            let input = if card.is_none_or(|card| card.accepts("input.image")) {
                "[text, image]"
            } else {
                "[text]"
            };
            format!(
                "          - id: {}\n{window}            input: {input}\n",
                json!(id)
            )
        })
        .collect()
}

/// A patch for the profile, in YAML. JSON scalars are YAML scalars, so `json!`
/// quotes each value.
fn patch(launch: &Launch<'_>, plan: bool) -> String {
    let model = json!(launch.model);
    let entries = model_entries(launch);
    let url = json!(launch.v1());
    let window = launch.context_tokens.unwrap_or(DEFAULT_CONTEXT_TOKENS);
    let output = launch.output_tokens.unwrap_or(DEFAULT_OUTPUT_TOKENS);
    let headers: String = headers(launch, plan)
        .iter()
        .map(|(name, value)| format!("          {name}: {}\n", json!(value)))
        .collect();
    format!(
        "- id: llm-pi-ai\n  config:\n    providers:\n      architect:\n        displayName: Architect Inference\n        apiKeyEnv: {KEY_VAR}\n        api: openai-completions\n        baseURL: {url}\n        headers:\n{headers}        defaultContextWindow: {window}\n        defaultMaxTokens: {output}\n        cacheRetention: long\n        compat:\n          supportsLongCacheRetention: true\n        models:\n{entries}- id: agent-default-model\n  config:\n    provider: architect\n    model: {model}\n{WEB_SEARCH_OFF}"
    )
}

fn plan(launch: &Launch<'_>) -> Plan {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut plan = Plan::new("dsh")
        .args(["web", "--patch", &format!("{home}/{PATCH_FILE}")])
        .key(launch);
    plan.files.push(ConfigFile {
        home_path: PATCH_FILE.to_string(),
        contents: patch(launch, true),
    });
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .snippet(
            "Set up",
            "bash",
            format!("export {KEY_VAR}=<your key>"),
        )
        .snippet(&format!("~/{PATCH_FILE}"), "yaml", patch(launch, false))
        .snippet("Run", "bash", format!("dsh web --patch ~/{PATCH_FILE}"))
        .note("The patch turns off web search, because it calls DeepSeek's own API. `web_fetch` stays.")
        .note("The model sends no reasoning effort. For a reasoning model, declare `reasoningEfforts` on its entry, for example `{low: low, high: high}`.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch() -> Launch<'static> {
        Launch {
            base_url: "https://router.example",
            api_key: "lq_secret",
            model: "architect.auto",
            ..Launch::default()
        }
    }

    fn card(id: &str, window: u64, parameters: &[&str]) -> crate::models::Card {
        crate::models::Card {
            id: id.into(),
            match_type: String::new(),
            job_kind: None,
            family: vec![],
            max_input_tokens: window,
            max_tokens: 0,
            supported_parameters: parameters.iter().map(|p| p.to_string()).collect(),
        }
    }

    #[test]
    fn a_name_without_tool_calls_is_left_out_but_the_chosen_model_stays() {
        let catalog = [
            card("no-tools", 8_000, &["text"]),
            card("architect.auto", 0, &["text"]),
        ];
        let launch = Launch {
            catalog: &catalog,
            ..launch()
        };
        let entries = model_entries(&launch);
        assert!(!entries.contains("no-tools"));
        assert!(entries.contains("\"architect.auto\""));
    }
}
