//! This file holds the setup guide for Codex and the plan that starts it.

use super::super::{
    Caps, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool, VIA_HEADER, VIA_VALUE, toml_string,
};

pub static TOOL: Tool = Tool {
    id: "codex",
    name: "Codex",
    aliases: &[],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("codex"),
    caps: Caps {
        model_filter: true,
        effort: true,
        resume: Some(&["resume", "--last"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// The headers of the provider, as an inline TOML table: the headers of the
/// tool in `own`, then the purchasing headers.
pub(super) fn header_table(launch: &Launch<'_>, own: &[(&'static str, &str)]) -> String {
    let headers: Vec<String> = own
        .iter()
        .map(|(name, value)| (*name, (*value).to_string()))
        .chain(launch.purchase_headers())
        .map(|(name, value)| format!("\"{name}\" = {}", toml_string(&value)))
        .collect();
    format!("{{ {} }}", headers.join(", "))
}

/// The Codex settings, as `key=value` pairs in TOML. Codex 0.95 and later
/// speak only the Responses API, so `wire_api` is not set.
///
/// `api_key_model_discovery` makes Codex read `model_catalog_url`. Without
/// it, Codex uses fallback metadata for each model. Web search runs on
/// OpenAI's servers, which the exchange cannot reach, so it is off.
///
/// A fork of Codex reads the same settings. It names itself in `own`, because
/// it sends the user agent of Codex.
pub(super) fn settings(launch: &Launch<'_>, own: &[(&'static str, &str)]) -> Vec<String> {
    let v1 = launch.v1();
    let mut settings = vec![
        format!("model={}", toml_string(launch.model)),
        "model_provider=\"architect\"".to_string(),
        "web_search=\"disabled\"".to_string(),
        "suppress_unstable_features_warning=true".to_string(),
        "features.api_key_model_discovery=true".to_string(),
        "model_providers.architect.name=\"Architect Inference\"".to_string(),
        format!("model_providers.architect.base_url={}", toml_string(&v1)),
        format!("model_providers.architect.env_key={}", toml_string(KEY_VAR)),
        format!(
            "model_providers.architect.model_catalog_url={}",
            toml_string(&format!("{v1}/codex/models{}", launch.filter_query()))
        ),
    ];
    if let Some(effort) = launch.effort {
        settings.push(format!("model_reasoning_effort={}", toml_string(effort)));
    }
    settings.push(format!(
        "model_providers.architect.http_headers={}",
        header_table(launch, own)
    ));
    settings
}

fn plan(launch: &Launch<'_>) -> Plan {
    Plan::new("codex")
        .args(
            settings(launch, &[(VIA_HEADER, VIA_VALUE)])
                .into_iter()
                .flat_map(|s| ["-c".to_string(), s]),
        )
        .key(launch)
}

fn guide(launch: &Launch<'_>) -> Guide {
    let v1 = launch.v1();
    let headers = header_table(launch, &[]);
    let profile = format!(
        "model = {model}\nmodel_provider = \"architect\"\nweb_search = \"disabled\"\nsuppress_unstable_features_warning = true\n\n[features]\napi_key_model_discovery = true\n\n[model_providers.architect]\nname = \"Architect Inference\"\nbase_url = {v1q}\nenv_key = \"{KEY_VAR}\"\nmodel_catalog_url = {catalog}\nhttp_headers = {headers}",
        model = toml_string(launch.model),
        v1q = toml_string(&v1),
        catalog = toml_string(&format!("{v1}/codex/models{}", launch.filter_query())),
    );
    Guide::default()
        .snippet("~/.codex/architect.config.toml", "toml", profile)
        .snippet(
            "Run",
            "bash",
            format!("export {KEY_VAR}=<your key>\ncodex --profile architect"),
        )
        .note("Codex 0.95 or later. The base URL ends in /v1: Codex adds /responses.")
}

#[cfg(test)]
mod tests {}
