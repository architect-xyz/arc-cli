//! Z Code is an app with its own settings screen. This file holds the settings to paste.

use super::super::{Guide, Launch, Tool};

pub static TOOL: Tool = Tool::app("zcode", "Z Code", &["z-code"], guide);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .field("Provider name", "Architect Inference")
        .field("API base URL", launch.v1())
        .key_field()
        .field("Model ID", launch.model)
        .field(
            "Provider options in ~/.zcode/v2/config.json",
            serde_json::json!({
                "headers": launch
                    .purchase_headers_with_default_cap()
                    .into_iter()
                    .collect::<std::collections::BTreeMap<_, _>>(),
            })
            .to_string(),
        )
        .note("Model Settings → Add Provider. Enter the OpenAI field only. The URL ends in /v1: Z Code adds /chat/completions.")
        .note("The form has no field for headers. Quit Z Code before you edit its config file.")
}

#[cfg(test)]
mod tests {}
