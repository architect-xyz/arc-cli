//! Which project files may run a setup command.
//!
//! A project file comes with a repository, so its setup command is code from
//! someone else. The person allows each file once. The record holds the hash
//! of the file, so a change asks again.

use crate::config::{Config, Settings};
use crate::ui::interactive;
use anyhow::{Context, Result, bail};
use console::style;
use sha2::{Digest, Sha256};
use std::fs;

fn digest(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

/// The path and the hash of the project file, when a project file is in use.
fn current(settings: &Settings) -> Result<(String, String)> {
    let layer = settings
        .layer
        .as_ref()
        .context("no project file is in use; run `arc init` first")?;
    let text = fs::read_to_string(&layer.path)
        .with_context(|| format!("cannot read {}", layer.path.display()))?;
    Ok((layer.path.display().to_string(), digest(&text)))
}

fn record(settings: &Settings, path: String, hash: Option<String>) -> Result<()> {
    let mut config = Config::load(&settings.path)?;
    match hash {
        Some(hash) => config.trusted_projects.insert(path, hash),
        None => config.trusted_projects.remove(&path),
    };
    config.save(&settings.path)
}

/// What the project file in use does with the person's name or machine: it
/// runs a command, and it spends from a workspace. The global file is the
/// person's own and grants nothing.
fn grants(settings: &Settings) -> Vec<String> {
    let Some(layer) = &settings.layer else {
        return vec![];
    };
    let project = layer.current();
    let setup = project
        .worktree
        .as_ref()
        .and_then(|worktree| worktree.setup.as_ref())
        .map(|setup| format!("run `{setup}` in each new worktree"));
    let workspace = project
        .workspace
        .as_ref()
        .map(|workspace| format!("spend from the workspace `{workspace}`"));
    setup.into_iter().chain(workspace).collect()
}

/// Whether the project file in use is allowed to do what it asks. `None` when
/// there is no project file or it asks for nothing.
pub fn status(settings: &Settings) -> Option<bool> {
    if grants(settings).is_empty() {
        return None;
    }
    let (path, hash) = current(settings).ok()?;
    Some(settings.config.trusted_projects.get(&path) == Some(&hash))
}

/// Passes when the project file may do what it asks, and asks at a terminal
/// when it does not know the file yet.
pub fn require(settings: &Settings) -> Result<()> {
    let grants = grants(settings);
    if grants.is_empty() {
        return Ok(());
    }
    let (path, hash) = current(settings)?;
    if settings.config.trusted_projects.get(&path) == Some(&hash) {
        return Ok(());
    }
    let list = grants.join("\n  ");
    if !interactive() {
        bail!("{path} asks to:\n  {list}\nRead the file, then run `arc trust`");
    }
    eprintln!("{path} asks to:\n  {}", style(list).bold());
    if !crate::ui::confirm("Allow it?")? {
        bail!("not allowed; edit {path} or run `arc trust`");
    }
    record(settings, path, Some(hash))
}

/// Allows the file as it is now, without a question. For a change that the
/// person just made with `arc config`.
pub fn allow_current(settings: &Settings) -> Result<()> {
    if settings.layer.is_none() || grants(settings).is_empty() {
        return Ok(());
    }
    let (path, hash) = current(settings)?;
    record(settings, path, Some(hash))
}

/// `arc trust`: allow the project file as it is now. `--revoke` forgets it.
pub fn run(settings: &Settings, revoke: bool) -> Result<()> {
    let (path, hash) = current(settings)?;
    let list = grants(settings);
    if revoke {
        record(settings, path.clone(), None)?;
        println!(
            "{} {path} is no longer allowed to run a command or pick a workspace",
            style("✓").green().bold()
        );
    } else {
        record(settings, path.clone(), Some(hash))?;
        let what = if list.is_empty() {
            "asks for nothing".to_string()
        } else {
            format!("may {}", list.join(" and "))
        };
        println!("{} {path} {what}", style("✓").green().bold());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::env;

    fn settings(dir: &std::path::Path, file: &str) -> Settings {
        let path = dir.join(".liquid").join("config.toml");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, file).unwrap();
        let global = dir.join("global.toml");
        let mut settings = Settings::resolve(Config::default(), global, env(&[]));
        settings.use_project(path).unwrap();
        settings
    }

    #[test]
    fn a_project_setup_command_runs_only_after_the_person_allows_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = "[worktree]\nsetup = \"make\"\n";
        let mut settings = settings(dir.path(), file);
        assert!(require(&settings).is_err(), "no terminal, not allowed");

        run(&settings, false).unwrap();
        let saved = Config::load(&settings.path).unwrap();
        settings.config.trusted_projects = saved.trusted_projects;
        assert!(require(&settings).is_ok());

        let mut changed = self::settings(dir.path(), "[worktree]\nsetup = \"rm -rf x\"\n");
        changed.config.trusted_projects = settings.config.trusted_projects.clone();
        assert!(require(&changed).is_err(), "an edit asks again");

        run(&settings, true).unwrap();
        assert!(
            Config::load(&settings.path)
                .unwrap()
                .trusted_projects
                .is_empty()
        );
    }

    #[test]
    fn a_pinned_workspace_needs_the_same_allowance_and_a_plain_file_needs_none() {
        let dir = tempfile::tempdir().unwrap();
        let mut pinned = settings(dir.path(), "workspace = \"acme\"\n");
        assert_eq!(status(&pinned), Some(false));
        let e = require(&pinned).unwrap_err().to_string();
        assert!(e.contains("spend from the workspace `acme`"), "{e}");
        run(&pinned, false).unwrap();
        pinned.config.trusted_projects = Config::load(&pinned.path).unwrap().trusted_projects;
        assert_eq!(status(&pinned), Some(true));
        let plain = self::settings(tempfile::tempdir().unwrap().path(), "rank = \"fastest\"\n");
        assert_eq!(status(&plain), None);
        assert!(require(&plain).is_ok());
    }

    #[test]
    fn a_command_from_the_global_file_needs_no_check() {
        let settings = Settings::resolve(Config::default(), "g".into(), env(&[]));
        assert!(require(&settings).is_ok());
    }
}
