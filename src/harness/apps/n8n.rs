//! n8n is an app with its own settings screen. This file holds the settings to paste.

use super::super::{Guide, Launch, Tool};

pub static TOOL: Tool = Tool::app("n8n", "n8n", &[], guide);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .field("Base URL", launch.v1())
        .key_field()
        .field("Model", launch.model)
        .note("Set the base URL on the OpenAI credential, not on the node, so every node that uses it goes through the exchange.")
        .note("Paste a workflow below on the canvas: text, images or video, with the HTTP Request node or the OpenAI node. The HTTP Request node needs a Bearer Auth credential named Architect Inference with the key. The OpenAI node needs the OpenAI credential, named Architect Inference.")
        .recipe_code("n8n", launch)
}
