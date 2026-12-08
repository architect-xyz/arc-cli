//! `arc doctor`: what `arc` would use here, and what is wrong with it.

use crate::config::Settings;
use crate::ui::table;
use crate::worktree::Repo;
use crate::{commands, trust};
use anyhow::Result;
use serde_json::{Map, Value};

pub fn doctor(settings: &Settings, json: bool) -> Result<()> {
    let mut rows: Vec<(&str, String)> = vec![];
    rows.push(("version", env!("CARGO_PKG_VERSION").to_string()));
    rows.push(("settings", settings.scope_label().to_string()));
    rows.push(("global file", settings.path.display().to_string()));
    let project = settings.layer.as_ref().map(|layer| &layer.path);
    rows.push((
        "project file",
        project.map_or("none".to_string(), |path| path.display().to_string()),
    ));
    if project.is_some() {
        let problems = commands::init::problems(settings);
        rows.push((
            "project check",
            if problems.is_empty() {
                "valid".to_string()
            } else {
                problems.join("; ")
            },
        ));
        rows.push((
            "project trust",
            match trust::status(settings) {
                None => "nothing to allow".to_string(),
                Some(true) => "allowed".to_string(),
                Some(false) => "not allowed: run `arc trust`".to_string(),
            },
        ));
    }
    rows.push(("router", settings.base_url.clone()));
    rows.push((
        "api key",
        if settings.key_from_env {
            "ARCHITECT_API_KEY".to_string()
        } else if settings.api_key.is_some() {
            "saved".to_string()
        } else {
            "none: run `arc login`".to_string()
        },
    ));
    rows.push((
        "workspace",
        settings
            .workspace_display()
            .unwrap_or_else(|| "unknown".to_string()),
    ));
    if let Some(pinned) = settings.pinned_workspace() {
        rows.push(("pinned workspace", pinned.to_string()));
    }
    rows.push((
        "default tool",
        settings
            .config
            .tool
            .clone()
            .unwrap_or_else(|| "the menu".to_string()),
    ));
    rows.push((
        "git",
        match Repo::current().and_then(|repo| repo.entries()) {
            Ok(entries) => format!("a repository, {} arc worktree(s)", entries.len()),
            Err(_) => "not in a repository".to_string(),
        },
    ));
    if json {
        let map: Map<String, Value> = rows
            .into_iter()
            .map(|(key, value)| (key.replace(' ', "_"), Value::String(value)))
            .collect();
        println!("{}", serde_json::to_string_pretty(&Value::Object(map))?);
    } else {
        let rows: Vec<Vec<String>> = rows
            .into_iter()
            .map(|(key, value)| vec![key.to_string(), value])
            .collect();
        println!("{}", table(&["check", "value"], &rows));
    }
    Ok(())
}
