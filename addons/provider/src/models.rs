//! Model names. The reservation routes name a model by its id only.

use crate::client::Client;
use crate::view;
use anyhow::{Context, Result};
use std::collections::HashMap;

pub struct Models(HashMap<String, String>);

impl Models {
    pub async fn load(client: &Client) -> Result<Self> {
        let models = client.get("/v1/account/model-registry").await?;
        let names = models
            .as_array()
            .into_iter()
            .flatten()
            .map(|model| (view::text(&model["id"]), view::text(&model["name"])))
            .collect();
        Ok(Self(names))
    }

    /// The id of the model with this exact name.
    pub fn id(&self, name: &str) -> Result<&str> {
        self.0
            .iter()
            .find(|(_, known)| known.as_str() == name)
            .map(|(id, _)| id.as_str())
            .with_context(|| format!("no approved model has the name {name:?}"))
    }

    /// The name of a model, or its id when the model is no longer approved.
    pub fn name(&self, id: &serde_json::Value) -> String {
        let id = view::text(id);
        self.0.get(&id).cloned().unwrap_or(id)
    }
}
