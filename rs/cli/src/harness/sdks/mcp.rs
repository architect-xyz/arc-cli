//! MCP is a client library. This file holds the code to copy.

use super::super::{Dialect, Guide, Launch, Tool};

pub static TOOL: Tool = Tool::library("mcp", "MCP", &["mcp-client"], Dialect::OpenAi, guide);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default()
        .recipe_code("mcp", launch)
        .note("The exchange takes OpenAI tool definitions, so the code converts each MCP tool to that shape. The X-Title header names the client on your receipts.")
}
