//! ComfyUI loads the Architect Inference node from its `custom_nodes` folder. This file holds the install steps.

use super::super::{Guide, Launch, Tool};

pub static TOOL: Tool = Tool::app("comfyui", "ComfyUI", &["comfy"], guide);

fn guide(launch: &Launch<'_>) -> Guide {
    let mut guide = Guide::default()
        .note("Restart ComfyUI after the install. Open Settings → Architect Inference and paste the key into API key.")
        .note("The node has no input for the key, because ComfyUI would save it in each workflow and image. To skip the settings screen, set ARCHITECT_API_KEY before ComfyUI starts.");
    if launch.base_url != crate::config::DEFAULT_BASE_URL {
        guide = guide.field("Base URL", launch.base_url);
    }
    guide
}
