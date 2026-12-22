//! The key that Claude Code adds to each request as `x-api-key`.
//!
//! Claude Code sends a key next to the token of `ANTHROPIC_AUTH_TOKEN` when it
//! finds one: in `ANTHROPIC_API_KEY`, from the command of an `apiKeyHelper`
//! setting, or from a login with an Anthropic API key. The plan empties the
//! variable. The other two are outside the plan, so `claude auth status`
//! names them as `apiKeySource`, and a launch stops when it names one.

use super::super::super::env::Env;
use super::home_env;
use crate::claude_home::ClaudeHome;
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

/// Stops the launch when Claude Code, started in `dir` with the config
/// directory and the settings of `home`, would send a key of its own. `files`
/// are the settings files that Claude Code reads there. A Claude Code that
/// does not answer, such as a release with no `auth status`, does not stop the
/// launch.
pub async fn refuse_own_key(home: &ClaudeHome, dir: &Path, files: &[PathBuf]) -> Result<()> {
    let mut command = tokio::process::Command::new("claude");
    if let Some(settings) = &home.settings {
        command.arg("--settings").arg(settings);
    }
    command
        .args(["auth", "status", "--json"])
        .current_dir(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut env: Env = [("ANTHROPIC_API_KEY", "")].into_iter().collect();
    home_env(&mut env, home);
    env.apply(&mut command);
    let Ok(Ok(output)) = tokio::time::timeout(Duration::from_secs(10), command.output()).await
    else {
        return Ok(());
    };
    let status: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    let Some(source) = status["apiKeySource"].as_str() else {
        return Ok(());
    };
    let fix = match source {
        "/login managed key" => format!(
            "Run `CLAUDE_CONFIG_DIR={} claude auth logout` to remove that login, {WITHOUT_ARC}",
            super::super::super::shell_quote(&home.dir.display().to_string())
        ),
        "apiKeyHelper" => helper_fix(home, files),
        _ => format!("Remove that key, {WITHOUT_ARC}"),
    };
    bail!(
        "Claude Code would send the Anthropic key of {source} to the exchange with each request. {fix}"
    )
}

const WITHOUT_ARC: &str = "or start `claude` without `arc`.";

/// What the person can do about an `apiKeyHelper` setting. The settings file
/// of a plain `claude` reaches the launch through `--settings` when the person
/// shares it. A removal there would break that `claude`, so the fix is to stop
/// the share. Managed settings of an organization are in no file of `files`,
/// and the person cannot change them.
fn helper_fix(home: &ClaudeHome, files: &[PathBuf]) -> String {
    let sets_helper = |path: &&PathBuf| {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .is_some_and(|settings| !settings["apiKeyHelper"].is_null())
    };
    match home.settings.iter().chain(files).find(sets_helper) {
        Some(path) if home.settings.as_ref() == Some(path) => format!(
            "{} sets `apiKeyHelper`, and `arc claude` shares that file with a plain `claude`. \
             Run `arc config claude-share` and leave out `settings`, {WITHOUT_ARC}",
            path.display()
        ),
        Some(path) => format!(
            "Remove `apiKeyHelper` from {}, {WITHOUT_ARC}",
            path.display()
        ),
        None => "No settings file that `arc` reads sets `apiKeyHelper`. Settings that your \
                 organization manages can set it, and `arc claude` cannot replace them. Start \
                 `claude` without `arc`."
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helper_fix_names_the_file_and_keeps_a_shared_file_whole() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("project.json");
        let shared = root.path().join("plain.json");
        let mut home = ClaudeHome {
            dir: root.path().join("arc"),
            header: None,
            settings: None,
            tracks_model: false,
        };
        let files = vec![project.clone()];
        assert!(helper_fix(&home, &files).contains("organization"));

        std::fs::write(&project, r#"{"apiKeyHelper":"echo k"}"#).unwrap();
        let fix = helper_fix(&home, &files);
        assert!(fix.contains(&project.display().to_string()), "{fix}");

        std::fs::write(&shared, r#"{"apiKeyHelper":"echo k"}"#).unwrap();
        home.settings = Some(shared.clone());
        let fix = helper_fix(&home, &files);
        assert!(
            fix.contains(&shared.display().to_string()) && fix.contains("arc config claude-share"),
            "a removal from the shared file would break the plain claude: {fix}"
        );
    }
}
