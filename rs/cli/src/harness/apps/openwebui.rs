//! Open WebUI is an app with its own settings screen. This file holds the settings to paste.

use super::super::{Guide, Launch, Tool};

pub static TOOL: Tool = Tool::app("openwebui", "Open WebUI", &["open-webui"], guide);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .field("Base URL", launch.v1())
        .key_field()
        .note("Settings → Connections → OpenAI API → add a connection. Every model on the book appears in the picker.")
}
