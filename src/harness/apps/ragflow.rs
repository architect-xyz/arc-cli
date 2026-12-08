//! RAGFlow is an app with its own settings screen. This file holds the settings to paste.

use super::super::{Guide, Launch, Tool};

pub static TOOL: Tool = Tool::app("ragflow", "RAGFlow", &[], guide);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .field("Base URL", launch.v1())
        .key_field()
        .field("Chat model", launch.model)
        .field("Embedding model", "text-embedding-3-small")
        .note("User settings → Model providers → OpenAI-API-Compatible. Keep one embedding model for one dataset.")
}
