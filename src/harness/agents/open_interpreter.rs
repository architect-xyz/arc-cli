//! This file holds the setup guide for Open Interpreter and the plan that starts it.

use super::{
    super::{
        Caps, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool, VIA_HEADER, VIA_VALUE, toml_string,
    },
    codex,
};

/// Open Interpreter is a fork of Codex and sends the user agent of Codex. The
/// exchange reads this title first, so the receipt names the right tool.
const TITLE: (&str, &str) = ("X-Title", "Open Interpreter");

pub static TOOL: Tool = Tool {
    id: "open-interpreter",
    name: "Open Interpreter",
    aliases: &["interpreter"],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("interpreter"),
    caps: Caps {
        model_filter: true,
        effort: true,
        resume: Some(&["resume", "--last"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// The settings are those of Codex, for this session only, so
/// `~/.openinterpreter` keeps the settings of the person.
fn plan(launch: &Launch<'_>) -> Plan {
    Plan::new("interpreter")
        .args(
            codex::settings(launch, &[TITLE, (VIA_HEADER, VIA_VALUE)])
                .into_iter()
                .flat_map(|setting| ["-c".to_string(), setting]),
        )
        .key(launch)
}

fn guide(launch: &Launch<'_>) -> Guide {
    let v1 = launch.v1();
    let profile = format!(
        "model = {model}\nmodel_provider = \"architect\"\nweb_search = \"disabled\"\n\n[model_providers.architect]\nname = \"Architect Inference\"\nbase_url = {base_url}\nenv_key = \"{KEY_VAR}\"\nmodel_catalog_url = {catalog}\nhttp_headers = {headers}",
        model = toml_string(launch.model),
        base_url = toml_string(&v1),
        catalog = toml_string(&format!("{v1}/codex/models{}", launch.filter_query())),
        headers = codex::header_table(launch, &[TITLE]),
    );
    Guide::default()
        .snippet("~/.openinterpreter/architect.config.toml", "toml", profile)
        .snippet(
            "Run",
            "bash",
            format!("export {KEY_VAR}=<your key>\ninterpreter --profile architect"),
        )
        .note("The base URL ends in /v1: Open Interpreter adds /responses.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch() -> Launch<'static> {
        Launch {
            base_url: "https://x.test",
            api_key: "sk-architect-test",
            model: "m",
            cap_usd: Some(0.5),
            ..Launch::default()
        }
    }

    #[test]
    fn the_plan_points_open_interpreter_at_the_exchange_and_names_it() {
        let plan = TOOL.plan(&launch()).expect("Open Interpreter has a plan");
        assert_eq!(plan.program, "interpreter");
        for setting in [
            r#"model="m""#,
            r#"model_provider="architect""#,
            r#"model_providers.architect.base_url="https://x.test/v1""#,
            r#"model_providers.architect.env_key="ARCHITECT_API_KEY""#,
            r#"model_providers.architect.model_catalog_url="https://x.test/v1/codex/models""#,
            r#"model_providers.architect.http_headers={ "X-Title" = "Open Interpreter", "x-architect-via" = "arc-cli", "x-architect-cap-usd" = "0.50", "x-architect-reasoning-fallback" = "any" }"#,
        ] {
            assert!(
                plan.args.windows(2).any(|pair| pair == ["-c", setting]),
                "{setting} is not in {:?}",
                plan.args
            );
        }
        assert_eq!(plan.env.get(KEY_VAR), Some("sk-architect-test"));
        assert!(plan.files.is_empty());
    }

    #[test]
    fn the_guide_caps_each_request_and_never_holds_the_key() {
        let guide = TOOL.guide(&launch());
        let profile = &guide.snippets[0].code;
        assert!(
            profile.contains(r#"http_headers = { "X-Title" = "Open Interpreter", "x-architect-cap-usd" = "0.50", "x-architect-reasoning-fallback" = "any" }"#),
            "{profile}"
        );
        assert!(!format!("{guide:?}").contains("sk-architect-test"));
        assert_eq!(
            guide.install.as_deref(),
            Some("curl -fsSL https://www.openinterpreter.com/install | sh")
        );
    }
}
