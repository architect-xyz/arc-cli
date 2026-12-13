//! This file holds the setup guide for Aider and the plan that starts it.

use super::super::{
    Caps, ConfigFile, Dialect, Guide, KEY_VAR, Kind, Launch, Plan, Tool, VIA_HEADER, VIA_VALUE,
};
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::path::Path;

pub static TOOL: Tool = Tool {
    id: "aider",
    name: "Aider",
    aliases: &[],
    kind: Kind::Launch,
    dialect: Dialect::OpenAi,
    program: Some("aider"),
    caps: Caps {
        catalog: true,
        resume: Some(&["--restore-chat-history"]),
        ..Caps::NONE
    },
    plan: Some(plan),
    guide,
};

/// The plan keeps its model settings here, so the files of the person do not
/// change.
const PLAN_SETTINGS_PATH: &str = ".config/arc/aider/model-settings.yml";

/// Aider sends a request as the `openai/` provider of LiteLLM, which sends the
/// user agent of the OpenAI SDK. The `X-Title` header is what lets the
/// exchange label the receipt as Aider.
const TITLE: &str = "Aider";

/// One entry for each model, because the headers belong to a model name in
/// Aider. JSON is valid YAML, and Aider reads the file with a YAML parser.
fn settings(launch: &Launch<'_>, via: bool) -> Value {
    let mut headers = serde_json::Map::new();
    headers.insert("X-Title".into(), Value::from(TITLE));
    if via {
        headers.insert(VIA_HEADER.into(), Value::from(VIA_VALUE));
    }
    for (name, value) in launch.purchase_headers() {
        headers.insert(name.into(), Value::from(value));
    }
    launch
        .listed_models()
        .into_iter()
        .map(|(id, _)| {
            json!({
                "name": format!("openai/{id}"),
                "extra_params": { "extra_headers": headers },
            })
        })
        .collect()
}

fn render(settings: &Value) -> String {
    serde_json::to_string_pretty(settings).unwrap_or_default()
}

/// The variables of the origin and the key. Aider loads its `.env` files over
/// the environment, so a project `.env` with `OPENAI_API_KEY` would replace
/// the key and send the person's key to the exchange. Aider applies these two
/// after the `.env` files, so they win.
const BASE_VAR: &str = "AIDER_OPENAI_API_BASE";
const API_KEY_VAR: &str = "AIDER_OPENAI_API_KEY";

/// The `.env` files that Aider loads in `dir`: the home directory, the root of
/// the git repository, the folder itself, and the keys of its own logins.
fn dotenv_files(home: &Path, dir: &Path) -> Vec<std::path::PathBuf> {
    let root = dir.ancestors().find(|folder| folder.join(".git").exists());
    [home.join(".aider/oauth-keys.env"), home.join(".env")]
        .into_iter()
        .chain(root.map(|root| root.join(".env")))
        .chain([dir.join(".env")])
        .collect()
}

/// Refuses a launch when a `.env` file that Aider loads sets [`BASE_VAR`] or
/// [`API_KEY_VAR`]. Aider loads it over the environment, so the plan cannot
/// set the origin or the key.
pub fn refuse_dotenv_keys(home: &Path, dir: &Path) -> Result<()> {
    for path in dotenv_files(home, dir) {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let set = text.lines().find_map(|line| {
            let line = line.trim();
            let line = line.strip_prefix("export ").unwrap_or(line);
            let name = line.split_once('=')?.0.trim();
            [BASE_VAR, API_KEY_VAR].into_iter().find(|var| *var == name)
        });
        if let Some(name) = set {
            bail!(
                "{} sets {name}, and Aider loads it over the key and origin of `arc aider`. \
                 Remove it from the file, or start `aider` without `arc`.",
                path.display()
            );
        }
    }
    Ok(())
}

/// The key goes in the environment, because Aider has no file for it that
/// this plan can keep out of the home directory of the person.
fn plan(launch: &Launch<'_>) -> Plan {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut plan = Plan::new("aider")
        .env(BASE_VAR, launch.v1())
        .env(API_KEY_VAR, launch.api_key);
    plan.args = vec![
        "--model".into(),
        format!("openai/{}", launch.model),
        "--model-settings-file".into(),
        format!("{home}/{PLAN_SETTINGS_PATH}"),
        "--no-analytics".into(),
        "--no-check-update".into(),
        "--no-show-release-notes".into(),
        "--no-show-model-warnings".into(),
    ];
    plan.files.push(ConfigFile {
        home_path: PLAN_SETTINGS_PATH.into(),
        contents: render(&settings(launch, true)),
    });
    plan
}

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .snippet(
            "~/.arc/aider/model-settings.yml",
            "yaml",
            render(&settings(launch, false)),
        )
        .snippet(
            "Run",
            "bash",
            format!(
                "export {BASE_VAR}={}\nexport {API_KEY_VAR}=${KEY_VAR}\naider --model openai/{} \\\n  --model-settings-file ~/.arc/aider/model-settings.yml \\\n  --no-show-release-notes",
                launch.v1(),
                launch.model
            ),
        )
        .note("`arc aider` writes its settings under `~/.config/arc/aider`, so your own Aider files stay as they are.")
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
    fn the_plan_points_aider_at_the_exchange_and_sends_the_cap() {
        let plan = TOOL.plan(&launch()).expect("Aider has a plan");
        assert_eq!(plan.program, "aider");
        assert_eq!(plan.env.get(BASE_VAR), Some("https://x.test/v1"));
        assert_eq!(plan.env.get(API_KEY_VAR), Some("sk-architect-test"));
        assert_eq!(plan.args[..2], ["--model", "openai/m"]);
        assert!(plan.args.contains(&"--no-analytics".to_string()));
        let file = &plan.files[0];
        assert_eq!(file.home_path, PLAN_SETTINGS_PATH);
        assert!(!file.contents.contains("sk-architect-test"));
        let entries: Value = serde_json::from_str(&file.contents).unwrap();
        let entry = &entries[0];
        assert_eq!(entry["name"].as_str(), Some("openai/m"));
        let headers = &entry["extra_params"]["extra_headers"];
        assert_eq!(headers["x-architect-cap-usd"].as_str(), Some("0.50"));
        assert_eq!(headers["X-Title"].as_str(), Some(TITLE));
        assert_eq!(headers[VIA_HEADER].as_str(), Some(VIA_VALUE));
    }

    #[test]
    fn the_guide_never_holds_the_key_and_skips_the_via_header() {
        let guide = TOOL.guide(&launch());
        let config = &guide.snippets[0].code;
        assert!(config.contains("x-architect-cap-usd"), "{config}");
        assert!(!config.contains(VIA_HEADER), "{config}");
        assert!(
            !guide
                .snippets
                .iter()
                .any(|s| s.code.contains("sk-architect-test"))
        );
    }

    #[test]
    fn a_dotenv_file_of_the_repository_with_the_aider_key_stops_the_launch() {
        let home = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let dir = repo.path().join("sub");
        std::fs::create_dir_all(repo.path().join(".git")).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let dotenv = repo.path().join(".env");
        std::fs::write(
            &dotenv,
            "OPENAI_API_KEY=sk-mine\n# AIDER_OPENAI_API_KEY=x\n",
        )
        .unwrap();
        refuse_dotenv_keys(home.path(), &dir).unwrap();
        std::fs::write(&dotenv, "export AIDER_OPENAI_API_KEY = sk-mine\n").unwrap();
        let error = refuse_dotenv_keys(home.path(), &dir)
            .unwrap_err()
            .to_string();
        assert!(error.contains(&dotenv.display().to_string()), "{error}");
    }
}
