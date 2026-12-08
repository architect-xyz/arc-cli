//! LlamaIndex stores the vectors that you buy. This file holds the code to copy.

use super::super::{Dialect, Guide, Launch, Tool};

pub static TOOL: Tool = Tool::library("llamaindex", "LlamaIndex", &[], Dialect::OpenAi, guide);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default().recipe_code("llamaindex", launch)
}
