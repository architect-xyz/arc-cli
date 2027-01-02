//! The recipes in `recipes/` at the repository root.
//!
//! A recipe holds the install command and the environment variables of one
//! tool. The connect guide on the web reads the same files, so the two cannot
//! set a tool up in different ways. See `recipes/README.md`.

use super::{DEFAULT_OUTPUT_TOKENS, KEY_VAR, Launch};
use std::collections::BTreeMap;
use std::sync::LazyLock;

const FILES: &[(&str, &str)] = &[
    ("aider", include_str!("../../recipes/aider.toml")),
    (
        "anthropic-sdk",
        include_str!("../../recipes/anthropic-sdk.toml"),
    ),
    (
        "claude-agent-sdk",
        include_str!("../../recipes/claude-agent-sdk.toml"),
    ),
    (
        "claude-code",
        include_str!("../../recipes/claude-code.toml"),
    ),
    ("cline", include_str!("../../recipes/cline.toml")),
    ("codewhale", include_str!("../../recipes/codewhale.toml")),
    ("codex", include_str!("../../recipes/codex.toml")),
    ("deepagents", include_str!("../../recipes/deepagents.toml")),
    ("comfyui", include_str!("../../recipes/comfyui.toml")),
    (
        "copilot-cli",
        include_str!("../../recipes/copilot-cli.toml"),
    ),
    ("crush", include_str!("../../recipes/crush.toml")),
    ("curl", include_str!("../../recipes/curl.toml")),
    (
        "deepseek-harness",
        include_str!("../../recipes/deepseek-harness.toml"),
    ),
    (
        "factory-droid",
        include_str!("../../recipes/factory-droid.toml"),
    ),
    ("freehand", include_str!("../../recipes/freehand.toml")),
    ("goose", include_str!("../../recipes/goose.toml")),
    ("grok-build", include_str!("../../recipes/grok-build.toml")),
    (
        "hermes-agent",
        include_str!("../../recipes/hermes-agent.toml"),
    ),
    ("kilo", include_str!("../../recipes/kilo.toml")),
    ("kimi-cli", include_str!("../../recipes/kimi-cli.toml")),
    ("langchain", include_str!("../../recipes/langchain.toml")),
    ("litellm", include_str!("../../recipes/litellm.toml")),
    ("llamaindex", include_str!("../../recipes/llamaindex.toml")),
    ("mcp", include_str!("../../recipes/mcp.toml")),
    ("n8n", include_str!("../../recipes/n8n.toml")),
    ("nanobot", include_str!("../../recipes/nanobot.toml")),
    ("omp", include_str!("../../recipes/omp.toml")),
    (
        "open-interpreter",
        include_str!("../../recipes/open-interpreter.toml"),
    ),
    (
        "openai-agents-sdk",
        include_str!("../../recipes/openai-agents-sdk.toml"),
    ),
    ("openai-sdk", include_str!("../../recipes/openai-sdk.toml")),
    ("openclaw", include_str!("../../recipes/openclaw.toml")),
    ("opencode", include_str!("../../recipes/opencode.toml")),
    (
        "openhands-cli",
        include_str!("../../recipes/openhands-cli.toml"),
    ),
    (
        "openhands-sdk",
        include_str!("../../recipes/openhands-sdk.toml"),
    ),
    ("pgvector", include_str!("../../recipes/pgvector.toml")),
    ("pi", include_str!("../../recipes/pi.toml")),
    ("pinecone", include_str!("../../recipes/pinecone.toml")),
    ("qdrant", include_str!("../../recipes/qdrant.toml")),
    ("qwen-code", include_str!("../../recipes/qwen-code.toml")),
    (
        "mistral-vibe",
        include_str!("../../recipes/mistral-vibe.toml"),
    ),
    ("vercel-ai", include_str!("../../recipes/vercel-ai.toml")),
    ("zcode", include_str!("../../recipes/zcode.toml")),
];

pub struct Recipe {
    /// The install text of the connect guide. It can name more than one way.
    pub install: Option<String>,
    /// The one command that `arc` runs. It is `install` when the recipe has
    /// no `[cli]` table, because a script of more than one way must not run.
    pub cli_install: Option<String>,
    configure: Option<String>,
    env: Vec<(String, String)>,
    code: Vec<CodeSample>,
}

/// One code sample of a recipe, in one language.
struct CodeSample {
    label: String,
    language: &'static str,
    content: String,
}

/// The languages of the samples. A guide holds the name as a `&'static str`.
fn language(name: &str) -> &'static str {
    ["bash", "json", "python", "sql", "typescript"]
        .into_iter()
        .find(|known| *known == name)
        .unwrap_or_else(|| panic!("a recipe sample has the unknown language {name}"))
}

static RECIPES: LazyLock<BTreeMap<&'static str, Recipe>> = LazyLock::new(|| {
    FILES
        .iter()
        .map(|(id, text)| (*id, Recipe::parse(id, text)))
        .collect()
});

/// The recipe of a tool, if it has one.
pub fn get(id: &str) -> Option<&'static Recipe> {
    RECIPES.get(id)
}

impl Recipe {
    fn parse(id: &str, text: &str) -> Self {
        let table: toml::Table = text
            .parse()
            .unwrap_or_else(|e| panic!("recipe {id} is not valid TOML: {e}"));
        let string = |table: &toml::Table, key: &str| {
            table.get(key).and_then(|v| v.as_str()).map(str::to_string)
        };
        let install = string(&table, "install");
        let cli_install = table
            .get("cli")
            .and_then(|cli| cli.as_table())
            .and_then(|cli| string(cli, "install"))
            .or_else(|| install.clone());
        let configure = string(&table, "configure");
        let env = table
            .get("env")
            .and_then(|env| env.get("vars"))
            .and_then(|vars| vars.as_table())
            .map(|vars| {
                vars.iter()
                    .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_string())))
                    .collect::<BTreeMap<_, _>>()
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();
        let code = table
            .get("code")
            .and_then(|code| code.as_array())
            .map(|samples| {
                samples
                    .iter()
                    .filter_map(|sample| {
                        let sample = sample.as_table()?;
                        Some(CodeSample {
                            label: string(sample, "label")?,
                            language: language(&string(sample, "language")?),
                            content: string(sample, "content")?,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            install,
            cli_install,
            configure,
            env,
            code,
        }
    }

    /// The variables the tool reads, sorted by name. The order of the file does
    /// not count, because a formatter may sort it. `token` replaces
    /// the reference to the key. A variable named `ARCHITECT_API_KEY` holds a
    /// placeholder for tests and is left out, because a plan or a guide
    /// sets the key by its own rules.
    pub fn env(&self, launch: &Launch<'_>, token: &str) -> Vec<(String, String)> {
        let values = values(launch);
        self.env
            .iter()
            .filter(|(name, _)| name != KEY_VAR)
            .map(|(name, value)| {
                let value = fill(value, &values).replace(&format!("${KEY_VAR}"), token);
                (name.clone(), value)
            })
            .collect()
    }

    /// The configure script of the tool, with its tokens filled in. The key
    /// stays `$ARCHITECT_API_KEY`.
    pub fn configure(&self, launch: &Launch<'_>) -> Option<String> {
        let values = values(launch);
        self.configure.as_deref().map(|text| fill(text, &values))
    }

    /// The code samples of the tool, as `(label, language, code)`. A line that
    /// holds only `{{env_python}}` or `{{env_typescript}}` becomes one line for
    /// each variable of the recipe, with the indent of the token. The key stays
    /// a read from the environment of the program.
    pub fn code(&self, launch: &Launch<'_>) -> Vec<(String, &'static str, String)> {
        let values = values(launch);
        let env = self.env(launch, &format!("${KEY_VAR}"));
        self.code
            .iter()
            .map(|sample| {
                let with_env: String = sample
                    .content
                    .split('\n')
                    .map(|line| env_block(line, &env).unwrap_or_else(|| line.to_string()))
                    .collect::<Vec<_>>()
                    .join("\n");
                (
                    sample.label.clone(),
                    sample.language,
                    fill(&with_env, &values),
                )
            })
            .collect()
    }
}

/// The variable that holds the key for the Claude Code process of the Agent SDK.
const TOKEN_VARIABLE: &str = "ANTHROPIC_AUTH_TOKEN";

fn env_block(line: &str, env: &[(String, String)]) -> Option<String> {
    let indent_len = line.len() - line.trim_start().len();
    let (indent, token) = line.split_at(indent_len);
    let entry: fn(&str, &str) -> String = match token {
        "{{env_python}}" => |name, value| {
            let value = if name == TOKEN_VARIABLE {
                format!("os.environ[\"{KEY_VAR}\"]")
            } else {
                serde_json::to_string(value).unwrap_or_default()
            };
            format!("\"{name}\": {value},")
        },
        "{{env_typescript}}" => |name, value| {
            let value = if name == TOKEN_VARIABLE {
                format!("process.env.{KEY_VAR}")
            } else {
                format!("'{}'", value.replace('\'', "\\'"))
            };
            format!("{name}: {value},")
        },
        _ => return None,
    };
    Some(
        env.iter()
            .map(|(name, value)| format!("{indent}{}", entry(name, value)))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// What the tokens of a recipe take for this request. `cap_usd` is set only
/// when there is a cap. Otherwise a token keeps its default.
fn values(launch: &Launch<'_>) -> Vec<(&'static str, String)> {
    let mut values = vec![
        ("origin", launch.base_url.to_string()),
        ("model", launch.model.to_string()),
        (
            "models",
            serde_json::json!({ launch.model: {}, "architect.auto": {} }).to_string(),
        ),
        (
            "context_limit",
            launch.context_tokens.unwrap_or(128_000).to_string(),
        ),
        (
            "output_limit",
            launch
                .output_tokens
                .unwrap_or(DEFAULT_OUTPUT_TOKENS)
                .to_string(),
        ),
        ("keys_hint", "Create a key on the API keys page".to_string()),
        (
            "reasoning_fallback",
            launch.reasoning_fallback().to_string(),
        ),
    ];
    if let Some(cap) = launch.cap_header_value() {
        values.push(("cap_usd", cap));
    }
    values
}

/// Fills in the tokens of a recipe text. `{{name}}` takes its value, and
/// `{{name:default}}` takes the default when there is no value. A token with
/// neither is a mistake in the recipe, which a test finds.
fn fill(text: &str, values: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let name_len = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(after.len());
        let (name, tail) = after.split_at(name_len);
        let parsed = if name.is_empty() {
            None
        } else if let Some(remaining) = tail.strip_prefix("}}") {
            Some((None, remaining))
        } else {
            tail.strip_prefix(':').and_then(|fallback| {
                let end = fallback.find("}}")?;
                Some((Some(&fallback[..end]), &fallback[end + 2..]))
            })
        };
        match parsed {
            Some((fallback, remaining)) => {
                let value = values
                    .iter()
                    .find(|(known, _)| *known == name)
                    .map(|(_, value)| value.as_str())
                    .or(fallback)
                    .unwrap_or_else(|| panic!("unknown recipe token {{{{{name}}}}}"));
                out.push_str(value);
                rest = remaining;
            }
            None => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::all;

    fn sample_launch(cap: Option<f64>) -> Launch<'static> {
        Launch {
            base_url: "https://x.test",
            api_key: "k",
            model: "m",
            cap_usd: cap,
            ..Launch::default()
        }
    }

    #[test]
    fn every_recipe_file_is_embedded() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/recipes");
        let mut on_disk: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|entry| {
                let name = entry.unwrap().file_name().into_string().unwrap();
                name.strip_suffix(".toml").map(str::to_string)
            })
            .collect();
        on_disk.sort();
        let mut embedded: Vec<&str> = FILES.iter().map(|(id, _)| *id).collect();
        embedded.sort_unstable();
        assert_eq!(on_disk, embedded, "add each recipe to FILES");
    }

    #[test]
    fn a_library_guide_shows_the_samples_of_its_recipe() {
        for tool in all().iter().filter(|tool| !tool.kind.is_startable()) {
            let Some(recipe) = get(tool.id) else { continue };
            let snippets = tool.guide(&sample_launch(None)).snippets;
            for (label, _, code) in recipe.code(&sample_launch(None)) {
                assert!(
                    snippets.iter().any(|s| s.label == label && s.code == code),
                    "{} has no sample {label}",
                    tool.id
                );
            }
        }
    }

    #[test]
    fn a_cap_goes_into_the_curl_sample_after_the_content_type() {
        let launch = sample_launch(Some(0.25));
        let curl = all().iter().find(|tool| tool.id == "curl").unwrap();
        let code = &curl.guide(&launch).snippets[0].code;
        assert!(code.contains(
            "  -H \"Content-Type: application/json\" \\\n  -H \"x-architect-cap-usd: 0.25\" \\\n  -d '"
        ));
        let plain = curl.guide(&sample_launch(None)).snippets[0].code.clone();
        assert!(!plain.contains("x-architect-cap-usd"));
    }
}
