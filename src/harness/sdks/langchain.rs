//! LangChain is a library or a command. This file holds the code to copy.

use super::super::{Dialect, Guide, Launch, Tool};

pub static TOOL: Tool = Tool::library("langchain", "LangChain", &[], Dialect::OpenAi, guide);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default().recipe_code("langchain", launch)
}
