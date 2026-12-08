//! OpenAI SDK is a library or a command. This file holds the code to copy.

use super::super::{Dialect, Guide, Launch, Tool};

pub static TOOL: Tool = Tool::library(
    "openai-sdk",
    "OpenAI SDK",
    &["openai"],
    Dialect::OpenAi,
    guide,
);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .recipe_code("openai-sdk", launch)
        .note("`arc exec -- <command>` sets OPENAI_BASE_URL and OPENAI_API_KEY, which these clients read.")
}
