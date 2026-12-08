//! Anthropic SDK is a library or a command. This file holds the code to copy.

use super::super::{Dialect, Guide, Launch, Tool};

pub static TOOL: Tool = Tool::library(
    "anthropic-sdk",
    "Anthropic SDK",
    &["anthropic"],
    Dialect::Anthropic,
    guide,
);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .recipe_code("anthropic-sdk", launch)
        .note("Use the origin without /v1: this client adds /v1/messages itself.")
}
