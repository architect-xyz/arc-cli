//! Cursor is an app with its own settings screen. This file holds the settings to paste.

use super::super::{Guide, Launch, Tool};

pub static TOOL: Tool = Tool::app("cursor", "Cursor", &[], guide);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .field("Base URL", launch.v1())
        .key_field()
        .field("Model", launch.model)
        .note("Settings → Models: turn on \"Override OpenAI Base URL\" and enter the URL.")
        .note("Cursor lists only models it knows. Add each name by hand and verify the key with the first one.")
        .note("Cursor cannot send a price bound. architect.auto has a cap of its own, so it works. To change the cap, use a preset.")
}
