//! Reason is a hosted agent with its own settings screen. This file holds the settings to paste.

use super::super::{Guide, Launch, Tool};

pub static TOOL: Tool = Tool::app("reason", "Reason", &[], guide);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .key_field()
        .field("Base URL", launch.v1())
        .field("API format", "openai-completions")
        .field("Model IDs", launch.model)
        .note("Open https://reasonmachines.com/customize?settings=1&tab=models (Settings → Models). Then select Custom → ⋯ → Add another API key.")
        .note("Reason calls the exchange from its own servers, not from this computer.")
        .note(&format!("Then run: reason --model byok:custom-endpoint:{}", launch.model))
        .note("Reason cannot send a price cap. architect.auto applies its own cap. To set a different cap, use a preset.")
}
