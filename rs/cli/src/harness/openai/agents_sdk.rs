//! OpenAI Agents SDK is a library or a command. This file holds the code to copy.

use super::super::{Dialect, Guide, Launch, Tool};

pub static TOOL: Tool = Tool::library(
    "openai-agents-sdk",
    "OpenAI Agents SDK",
    &["agents"],
    Dialect::OpenAi,
    guide,
);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .recipe_code("openai-agents-sdk", launch)
        .note("Use Responses over HTTP. Turn tracing off in the run config.")
}
