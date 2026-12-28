//! This file holds the setup guide for FreeHand and the plan that starts it.

use super::super::{Caps, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool, recipes};

pub static TOOL: Tool = Tool {
    id: "freehand",
    name: "FreeHand",
    aliases: &[],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("freehand"),
    caps: Caps {
        resume: Some(&["--continue"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// FreeHand takes its provider from these flags and reads the key from the
/// variable that `--api-key-env` names. The flags apply to this session only,
/// so `~/.freehand/config.json` does not change.
///
/// FreeHand cannot send extra headers, so the plan sends no purchasing
/// headers. The cap and the consent for another reasoning level that the setup
/// wrote to the file still apply. `--effort` is not passed: FreeHand refuses a level that its own
/// model table does not list for the model, and that table does not know the
/// names of the exchange.
fn flags(launch: &Launch<'_>) -> Vec<String> {
    [
        "--provider",
        "openai-chat",
        "--api-base",
        &launch.v1(),
        "--api-key-env",
        KEY_VAR,
        "--model",
        launch.model,
    ]
    .map(String::from)
    .to_vec()
}

fn plan(launch: &Launch<'_>) -> Plan {
    Plan::new("freehand").args(flags(launch)).key(launch)
}

/// The setup merges the exchange into `~/.freehand/config.json` and keeps
/// the other settings. The cap and the consent for another reasoning level go
/// in the body, because FreeHand sends
/// `request_extra` with each Chat Completions request and has no setting for
/// headers.
fn guide(launch: &Launch<'_>) -> Guide {
    let configure = recipes::get(TOOL.id)
        .and_then(|recipe| recipe.configure(launch))
        .expect("the freehand recipe has a configure script");
    Guide::default()
        .snippet("Set up (one time)", "bash", configure)
        .snippet("Run", "bash", format!("export {KEY_VAR}=<your key>\nfreehand"))
        .note("FreeHand runs commands with your permissions and asks for no approval. Run it in a container or a VM for code that you do not trust.")
        .note("`arc freehand` passes the provider as flags. It reads the cap and the reasoning rule of this setup from the file.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch() -> Launch<'static> {
        Launch {
            base_url: "https://x.test",
            api_key: "sk-architect-test",
            model: "m",
            ..Launch::default()
        }
    }

    #[test]
    fn the_plan_points_freehand_at_the_exchange() {
        let plan = TOOL.plan(&launch()).expect("FreeHand has a plan");
        assert_eq!(plan.program, "freehand");
        assert_eq!(
            plan.args,
            [
                "--provider",
                "openai-chat",
                "--api-base",
                "https://x.test/v1",
                "--api-key-env",
                KEY_VAR,
                "--model",
                "m",
            ]
        );
        assert_eq!(plan.env.get(KEY_VAR), Some("sk-architect-test"));
        assert!(plan.files.is_empty());
    }

    #[test]
    fn the_guide_puts_the_cap_in_the_body_and_never_the_key() {
        let guide = TOOL.guide(&Launch {
            cap_usd: Some(0.5),
            ..launch()
        });
        let config = &guide.snippets[0].code;
        assert!(config.contains(r#""cap_usd": 0.50}"#), "{config}");
        assert!(
            config.contains(r#""api_base": "https://x.test/v1""#),
            "{config}"
        );
        assert!(!config.contains("sk-architect-test"));
        assert_eq!(
            guide.install.as_deref(),
            Some(
                "# Python 3.10 or newer. Or: uv tool install freehand-ai\npip install freehand-ai"
            )
        );
    }
}
