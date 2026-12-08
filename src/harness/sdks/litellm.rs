//! LiteLLM is a library or a command. This file holds the code to copy.

use super::super::{Dialect, Guide, Launch, Tool};

pub static TOOL: Tool = Tool::library("litellm", "LiteLLM", &[], Dialect::OpenAi, guide);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .recipe_code("litellm", launch)
        .note("The openai/ prefix tells LiteLLM which API format to use. The exchange auctions the model after it.")
}
