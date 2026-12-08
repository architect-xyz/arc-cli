//! `arc init`: saves the settings that apply now to the project folder.
//! `arc init --check` reads the project file back and checks every value.

use crate::config::{Config, Settings, project};
use crate::{models, options, worktree};
use anyhow::{Context, Result, bail};
use console::style;

/// Writes `.arc/config.toml` in the current folder with the project
/// settings that apply now: the global ones with the project file of a folder
/// above laid over them. A `--global` run copies the global settings only.
pub fn init(settings: &Settings, force: bool, print: bool, check: bool) -> Result<()> {
    if check {
        return check_file(settings);
    }
    let project = settings.config.project();
    if print {
        print!("{}", toml::to_string_pretty(&project)?);
        return Ok(());
    }
    let dir = std::env::current_dir().context("cannot read the current folder")?;
    let path = project::new_path(&dir);
    if path.exists() && !force {
        bail!(
            "{} exists. Change a setting with `arc config`, or run `arc init --force` to replace the file",
            path.display()
        );
    }
    let path = write_project(settings)?;
    println!(
        "{} saved the settings to {}\n  Inside this folder `arc` now reads it and saves changes to it. `--global` uses the global settings instead.",
        style("✓").green().bold(),
        path.display()
    );
    Ok(())
}

/// Writes the settings that apply now to `.arc/config.toml` in the current
/// folder, and returns its path.
pub fn write_project(settings: &Settings) -> Result<std::path::PathBuf> {
    let dir = std::env::current_dir().context("cannot read the current folder")?;
    let path = project::new_path(&dir);
    settings.config.project().save(&path)?;
    Ok(path)
}

fn check_file(settings: &Settings) -> Result<()> {
    let layer = settings
        .layer
        .as_ref()
        .context("no project file is in use; run `arc init` first")?;
    let problems = problems(settings);
    if problems.is_empty() {
        println!(
            "{} {} is valid",
            style("✓").green().bold(),
            layer.path.display()
        );
        return Ok(());
    }
    for problem in &problems {
        eprintln!("{} {problem}", style("problem:").red().bold());
    }
    bail!("{} has {} problem(s)", layer.path.display(), problems.len())
}

/// What is wrong with the values of the project file in use, one line each.
/// The file already parses, because `Settings::load` reads it.
pub fn problems(settings: &Settings) -> Vec<String> {
    let Some(layer) = &settings.layer else {
        return vec![];
    };
    let file = layer.current();
    let mut scratch = Settings::resolve(Config::default(), "check".into(), |_| None);
    let mut problems = vec![];
    let mut check = |key: &str, value: String| {
        if let Err(e) = options::set(&mut scratch, key, &value) {
            problems.push(format!("{key}: {e:#}"));
        }
    };
    if let Some(rank) = &file.rank {
        check("rank", rank.clone());
    }
    if let Some(effort) = &file.effort {
        check("effort", effort.clone());
    }
    if let Some(ms) = file.ttft_ms {
        check("ttft", ms.to_string());
    }
    if let Some(rules) = &file.rules {
        check("rules", rules.clone());
    }
    if let Some(tokens) = file.context_tokens {
        check("context", tokens.to_string());
    }
    if let Some(tool) = &file.tool {
        check("tool", tool.clone());
    }
    if let Some(cap) = file.cap_usd
        && cap <= 0.0
    {
        problems.push("cap_usd: the cap must be more than $0".to_string());
    }
    if let Some(filter) = &file.model_filter
        && let Err(e) = models::filter::normalize(std::slice::from_ref(filter))
    {
        problems.push(format!("model_filter: {e:#}"));
    }
    if let Some(workspace) = &file.workspace
        && let Err(e) = settings.config.find_workspace(workspace)
    {
        problems.push(format!("workspace: {e:#}"));
    }
    if let Some(table) = &file.worktree {
        for path in &table.copy {
            if let Err(e) = worktree::inside_repo(path) {
                problems.push(format!("worktree.copy: {e:#}"));
            }
        }
        if table
            .base
            .as_deref()
            .is_some_and(|base| base.trim().is_empty())
        {
            problems.push("worktree.base: write a branch or commit, or remove the key".into());
        }
        if table
            .setup
            .as_deref()
            .is_some_and(|setup| setup.trim().is_empty())
        {
            problems.push("worktree.setup: write a command, or remove the key".into());
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::env;

    fn settings(file: &str) -> (tempfile::TempDir, Settings) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".liquid").join("config.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, file).unwrap();
        let mut settings = Settings::resolve(Config::default(), "g".into(), env(&[]));
        settings.use_project(path).unwrap();
        (dir, settings)
    }

    #[test]
    fn a_good_file_has_no_problem() {
        let file = "rank = \"economy\"\neffort = \"high\"\ncap_usd = 0.5\ntool = \"omp\"\n[worktree]\ncopy = [\".env\"]\n";
        assert_eq!(problems(&settings(file).1), Vec::<String>::new());
    }

    #[test]
    fn each_bad_value_is_named() {
        let file = "rank = \"best\"\ncap_usd = 0.0\ntool = \"nope\"\nworkspace = \"nowhere\"\nrules = \"x\"\n[worktree]\ncopy = [\"../x\", \"/etc\"]\nbase = \" \"\n";
        let (_dir, bad) = settings(file);
        let found = problems(&bad);
        for key in [
            "rank",
            "cap_usd",
            "tool",
            "workspace",
            "rules",
            "worktree.copy",
            "worktree.base",
        ] {
            assert!(found.iter().any(|p| p.starts_with(key)), "{key}: {found:?}");
        }
        assert!(check_file(&bad).is_err());
        assert!(check_file(&settings("rank = \"fastest\"").1).is_ok());
    }
}
