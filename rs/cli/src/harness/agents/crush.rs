//! This file holds the setup guide for Crush and the plan that starts it.

use super::super::{
    Caps, DEFAULT_OUTPUT_TOKENS, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool, VIA_HEADER,
    VIA_VALUE, shell_quote,
};

pub static TOOL: Tool = Tool {
    id: "crush",
    name: "Crush",
    aliases: &[],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("crush"),
    caps: Caps {
        catalog: true,
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

const DEFAULT_CONTEXT_TOKENS: u64 = 128_000;

/// The plan keeps its own `crushrc` here, so the person's file does not change.
const PLAN_CONFIG_DIR: &str = ".config/arc/crush";

/// Crush reads its providers from a `crushrc`, which is a shell script. The
/// script names the key variable and never holds the key.
fn crushrc(launch: &Launch<'_>, via: bool) -> String {
    let mut headers = vec![("X-Title", "Crush".to_string())];
    if via {
        headers.push((VIA_HEADER, VIA_VALUE.to_string()));
    }
    headers.extend(launch.purchase_headers());
    let headers: String = headers
        .into_iter()
        .map(|(name, value)| {
            format!(
                " \\\n  --extra-header {} {}",
                shell_quote(name),
                shell_quote(&value)
            )
        })
        .collect();
    let model = format!("architect/{}", launch.model);
    let fallback_window = launch.context_tokens.unwrap_or(DEFAULT_CONTEXT_TOKENS);
    let fallback_output = launch.output_tokens.unwrap_or(DEFAULT_OUTPUT_TOKENS);
    let models: String = launch
        .listed_models()
        .into_iter()
        .map(|(id, card)| {
            let window = if id == launch.model {
                fallback_window
            } else {
                card.and_then(|card| card.window())
                    .unwrap_or(DEFAULT_CONTEXT_TOKENS)
            };
            let output = card
                .and_then(|card| card.output_limit())
                .unwrap_or(fallback_output);
            format!(
                "model add {} --name {} --context-window {window} --default-max-tokens {output}\n",
                shell_quote(&format!("architect/{id}")),
                shell_quote(id),
            )
        })
        .collect();
    format!(
        "provider add architect --name 'Architect Inference' --type openai-compat \\\n  --base-url {} \\\n  --api-key \"${KEY_VAR}\"{headers}\n\
         {models}\
         model large {}\n\
         model small {}\n",
        shell_quote(&launch.v1()),
        shell_quote(&model),
        shell_quote(&model),
    )
}

fn plan(launch: &Launch<'_>) -> Plan {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut plan = Plan::new("crush")
        .env("CRUSH_GLOBAL_CONFIG", format!("{home}/{PLAN_CONFIG_DIR}"))
        .key(launch);
    plan.files.push(super::super::ConfigFile {
        home_path: format!("{PLAN_CONFIG_DIR}/crushrc"),
        contents: crushrc(launch, true),
    });
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .snippet(
            "~/.config/crush/architect.sh",
            "bash",
            crushrc(launch, false),
        )
        .snippet("Run", "bash", format!("export {KEY_VAR}=<your key>\ncrush"))
        .snippet(
            "Load it from ~/.config/crush/crushrc",
            "bash",
            "source ~/.config/crush/architect.sh".to_string(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_models_are_added_and_the_chosen_one_is_large_and_small() {
        let card = |id: &str| crate::models::Card {
            id: id.into(),
            match_type: "exact".into(),
            job_kind: None,
            family: vec![],
            max_input_tokens: 400_000,
            max_tokens: 8_192,
            supported_parameters: vec![],
        };
        let catalog = [card("gpt-5"), card("architect.auto")];
        let launch = Launch {
            base_url: "https://x.test",
            model: "architect.auto",
            catalog: &catalog,
            ..Launch::default()
        };
        let rc = crushrc(&launch, false);
        assert_eq!(rc.matches("model add ").count(), 2);
        assert!(rc.contains("model add 'architect/gpt-5' --name 'gpt-5' --context-window 400000 --default-max-tokens 8192"));
        assert!(rc.contains("model large 'architect/architect.auto'"));
    }
}
