//! curl is a library or a command. This file holds the code to copy.

use super::super::{Dialect, Guide, KEY_VAR, Launch, Tool, shell_quote};

/// One `-H` argument. A plain value keeps double quotes, like the rest of the
/// sample. A value with JSON or a quote in it goes in single quotes.
fn header_word(name: &str, value: &str) -> String {
    let plain = value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if plain {
        format!("\"{name}: {value}\"")
    } else {
        shell_quote(&format!("{name}: {value}"))
    }
}

pub static TOOL: Tool = Tool::library("curl", "curl", &[], Dialect::OpenAi, guide);

fn guide(launch: &Launch<'_>) -> Guide {
    let list = launch.filter.map(|filter| {
        format!(
            "curl \"{v1}/models?{filter}\" \\\n  -H \"Authorization: Bearer ${KEY_VAR}\"",
            v1 = launch.v1()
        )
    });
    let mut guide = Guide::default();
    if let Some(list) = list {
        guide = guide.snippet("List the models that pass the filter", "bash", list);
    }
    let mut guide = guide.recipe_code("curl", launch);
    // The recipe sends no purchasing headers. A request that has them needs
    // them in the command.
    let lines: String = launch
        .purchase_headers()
        .iter()
        .map(|(name, value)| format!("  -H {} \\\n", header_word(name, value)))
        .collect();
    if !lines.is_empty() {
        for snippet in &mut guide.snippets {
            snippet.code = snippet.code.replace(
                "  -H \"Content-Type: application/json\" \\\n",
                &format!("  -H \"Content-Type: application/json\" \\\n{lines}"),
            );
        }
    }
    guide.note("x-architect-cap-usd in the response is the most this job can be charged. The charge is usually less.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_request_carries_the_purchase_headers_and_quotes_the_rules() {
        let launch = Launch {
            base_url: "https://x.test",
            model: "architect.auto",
            cap_usd: Some(1.0),
            ttft_ms: Some(1500),
            rules: Some(r#"{"excluded_models":["it's"]}"#),
            ..Launch::default()
        };
        let guide = guide(&launch);
        let code = &guide.snippets.last().expect("a sample").code;
        assert!(
            code.contains("-H \"x-architect-cap-usd: 1.00\" \\\n"),
            "{code}"
        );
        assert!(
            code.contains("-H \"x-architect-ttft-ms: 1500\" \\\n"),
            "{code}"
        );
        assert!(
            code.contains(r#"-H 'x-architect-rules: {"excluded_models":["it'\''s"]}' \"#),
            "{code}"
        );
    }
}
