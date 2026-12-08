//! Roo Code is an app with its own settings screen. This file holds the settings to paste.

use super::super::{Tool, openai_compatible_guide};

pub static TOOL: Tool = Tool::app("roo", "Roo Code", &["roocode"], openai_compatible_guide);
