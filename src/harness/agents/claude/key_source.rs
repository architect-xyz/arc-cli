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
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

/// Stops the launch when Claude Code, started in `dir` with the config
/// directory and the settings of `home`, would send a key of its own. A
/// Claude Code that does not answer, such as a release with no
/// `auth status`, does not stop the launch.
pub async fn refuse_own_key(home: &ClaudeHome, dir: &Path) -> Result<()> {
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
            "Run `CLAUDE_CONFIG_DIR={} claude auth logout` to remove that login",
            super::super::super::shell_quote(&home.dir.display().to_string())
        ),
        "apiKeyHelper" => "Remove `apiKeyHelper` from the Claude Code settings".to_string(),
        _ => "Remove that key".to_string(),
    };
    bail!(
        "Claude Code would send the Anthropic key of {source} to the exchange with each request. \
         {fix}, or start `claude` without `arc`."
    )
}
