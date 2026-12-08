//! Claude Agent SDK is a library or a command. This file holds the code to copy.

use super::super::super::{Dialect, Guide, Launch, Tool};

pub static TOOL: Tool = Tool::library(
    "claude-agent-sdk",
    "Claude Agent SDK",
    &[],
    Dialect::Anthropic,
    guide,
);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .recipe_code("claude-agent-sdk", launch)
        .note("The SDK starts Claude Code with these variables. An empty setting_sources stops ~/.claude/settings.json from replacing them.")
}
