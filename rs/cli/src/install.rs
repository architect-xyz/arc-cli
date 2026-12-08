//! Installs a tool for the person, with the commands in its `install` text.

use crate::harness::Tool;
use crate::session;
use anyhow::{Context, Result, bail};
use tokio::process::Command;

/// Runs the install commands of the tool in a shell that owns the terminal.
/// Succeeds only when the tool's program is on `PATH` afterwards.
pub async fn run(tool: &Tool) -> Result<()> {
    let Some(script) = tool.install() else {
        bail!(
            "{} has no install command; see its documentation",
            tool.name
        );
    };
    eprintln!("Installing {}", tool.name);
    let status = Command::new("sh")
        .args(["-ec", script])
        .status()
        .await
        .context("cannot start `sh`")?;
    if !status.success() {
        bail!("the install of {} failed ({status})", tool.name);
    }
    if !session::installed(tool) {
        bail!(
            "{} installed, but `{}` is not on PATH; add its install directory to PATH and start `arc` again",
            tool.name,
            tool.program.unwrap_or(tool.id)
        );
    }
    Ok(())
}
