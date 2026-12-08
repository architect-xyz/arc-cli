//! RikkaHub is an Android app with its own settings screen. This file holds the settings to paste.

use super::super::{Guide, Launch, Tool};

pub static TOOL: Tool = Tool::app("rikkahub", "RikkaHub", &["rikka-hub"], guide);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .field("Name", "Architect Inference")
        .key_field()
        .field("API Base Url", launch.v1())
        .field("Model ID", launch.model)
        .field("Custom header name", "x-architect-cap-usd")
        .field("Custom header value", launch.cap_or_default())
        .note("Settings → Providers → +. Keep the type OpenAI and keep Response API off. The base URL ends in /v1.")
        .note("Add the header on the Advanced Settings tab of the provider. Auto refuses a request that has no price bound.")
}
