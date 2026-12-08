//! Cherry Studio is an app with its own settings screen. This file holds the settings to paste.

use super::super::{Guide, Launch, Tool};

pub static TOOL: Tool = Tool::app("cherry", "Cherry Studio", &["cherry-studio"], guide);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .field("Provider type", "OpenAI-compatible")
        .field("API host", launch.v1())
        .key_field()
        .field("Model", launch.model)
        .note("Settings → Model Providers → Add.")
}
