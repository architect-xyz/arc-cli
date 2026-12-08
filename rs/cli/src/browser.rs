//! Opens a page in the person's browser.

use std::process::{Command, Stdio};

/// Tries to open `url`. The caller has printed the address too, so a failure
/// here (no browser, a remote shell) loses nothing and is not an error.
pub fn open(url: &str) {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(target_os = "windows") {
        let mut command = Command::new("cmd");
        command.args(["/c", "start", ""]);
        command
    } else {
        Command::new("xdg-open")
    };
    // Detached and silent: the opener must not write over the prompt.
    let _started = command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}
