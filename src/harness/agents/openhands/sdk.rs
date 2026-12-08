//! OpenHands SDK is a library or a command. This file holds the code to copy.

use super::super::super::{Dialect, Guide, Launch, Tool};

pub static TOOL: Tool = Tool::library(
    "openhands-sdk",
    "OpenHands SDK",
    &[],
    Dialect::OpenAi,
    guide,
);

fn guide(launch: &Launch<'_>) -> Guide {
    Guide::default().recipe_code("openhands-sdk", launch)
}
