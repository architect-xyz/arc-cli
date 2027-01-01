//! Anonymous usage events: one per command, sent when the command ends.
//!
//! An event holds the command name, the id of the tool that the command
//! started, the CLI version, the operating system, whether the command
//! succeeded, how long it ran, and a random `install_id` that names this
//! machine. It holds no argument, prompt, model name, path, key or token.
//!
//! The first run makes the `install_id`, prints a notice and sends nothing, so
//! a person can opt out before any event leaves the machine. Opt out with
//! `arc telemetry off`, `INFERENCE_TELEMETRY=off` or `DO_NOT_TRACK=1`.
//!
//! The command does not wait for the network. It gives the event to a second
//! `arc` process, which sends it, and exits. A failure to send never changes
//! the result of the command.

use crate::config::{Config, Settings};
use anyhow::{Context, Result};
use console::style;
use serde::Serialize;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Nobody waits for the send, so a slow connection gets time to finish.
const SEND_TIMEOUT: Duration = Duration::from_secs(10);

/// The first argument of the process that sends an event. `arc` starts it, and
/// no person types it, so the help does not list it.
const SENDER: &str = "__send-usage-event";

/// The values of `INFERENCE_TELEMETRY` that turn the events off.
const OFF: &[&str] = &["0", "off", "false", "no", "disabled"];

pub const NOTICE: &str = "arc sends an anonymous usage event when a command ends: the command \
name, the CLI version, your operating system, and a random install id. It never sends prompts, \
arguments, file paths or keys. Nothing is sent on this run. Turn it off with \
`arc telemetry off` or INFERENCE_TELEMETRY=off.";

/// What the command sends. The server accepts these names.
#[derive(Debug, Serialize, PartialEq)]
pub struct Event {
    pub install_id: Uuid,
    pub cli_version: &'static str,
    pub os: &'static str,
    pub arch: &'static str,
    pub command: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<&'static str>,
    pub ok: bool,
    pub exit_code: i32,
    pub duration_ms: i64,
    pub interactive: bool,
    pub has_key: bool,
}

/// Why the events are on or off, in the words of `arc telemetry status`.
#[derive(Debug, PartialEq, Eq)]
pub enum State {
    On,
    OffByEnvironment(&'static str),
    OffBySetting,
}

impl State {
    pub fn is_on(&self) -> bool {
        matches!(self, Self::On)
    }
}

pub fn state(config: &Config, env: &impl Fn(&str) -> Option<String>) -> State {
    if env("INFERENCE_TELEMETRY")
        .is_some_and(|v| OFF.contains(&v.trim().to_ascii_lowercase().as_str()))
    {
        return State::OffByEnvironment("INFERENCE_TELEMETRY");
    }
    if env("DO_NOT_TRACK").is_some_and(|v| !matches!(v.trim(), "" | "0")) {
        return State::OffByEnvironment("DO_NOT_TRACK");
    }
    if config.telemetry == Some(false) {
        return State::OffBySetting;
    }
    State::On
}

pub fn current_state(config: &Config) -> State {
    state(config, &|name| std::env::var(name).ok())
}

/// A command that runs. Call [`Run::begin`] before the command and
/// [`Run::finish`] after it.
pub struct Run {
    command: &'static str,
    tool: Option<&'static str>,
    started: Instant,
    has_key: bool,
    interactive: bool,
    /// The path of `arc`, read before the command, because `arc update`
    /// replaces the file.
    exe: Option<PathBuf>,
}

impl Run {
    pub fn begin(settings: &Settings, command: &'static str, tool: Option<&'static str>) -> Self {
        Self {
            command,
            tool,
            started: Instant::now(),
            has_key: settings.api_key.is_some(),
            interactive: crate::ui::interactive(),
            exe: std::env::current_exe().ok(),
        }
    }

    fn event(&self, install_id: Uuid, result: &Result<i32>) -> Event {
        Event {
            install_id,
            cli_version: env!("CARGO_PKG_VERSION"),
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            command: self.command,
            tool: self.tool,
            // A tool that ran and exited with a code is a command that worked.
            // The code is the tool's own, so it is reported apart.
            ok: result.is_ok(),
            exit_code: result.as_ref().copied().unwrap_or(1),
            duration_ms: i64::try_from(self.started.elapsed().as_millis()).unwrap_or(i64::MAX),
            interactive: self.interactive,
            has_key: self.has_key,
        }
    }

    /// Starts the send of the event, unless the person turned the events off.
    pub fn finish(self, settings: &Settings, result: &Result<i32>) {
        if !current_state(&settings.config).is_on() {
            return;
        }
        let Some(id) = settings.config.install_id else {
            first_run(settings);
            return;
        };
        let Some(origin) = settings.account_url.as_deref() else {
            return;
        };
        let event = self.event(id, result);
        if let Some(exe) = &self.exe {
            // A lost event is not an error of the command.
            let _ = hand_over(exe, origin, &event);
        }
    }
}

/// Makes the install id and tells the person. If the file cannot be written,
/// the id is not kept and the next run tries again, so nothing is sent
/// without the notice having been shown once. It reads the file again, because
/// the command, or another `arc` during a long session, can have changed it.
fn first_run(settings: &Settings) {
    let Ok(mut config) = Config::load(&settings.path) else {
        return;
    };
    if config.install_id.is_some() {
        return;
    }
    config.install_id = Some(Uuid::new_v4());
    if config.save(&settings.path).is_err() {
        return;
    }
    eprintln!("{} {NOTICE}", style("note:").yellow().bold());
}

/// Starts the process that sends `event`. It holds no stream of this command,
/// so a script that reads the output does not wait for it. It is in a process
/// group of its own, so Ctrl-C in the terminal does not stop it.
fn hand_over(exe: &Path, origin: &str, event: &Event) -> Result<()> {
    let body = serde_json::to_vec(event)?;
    let mut command = Command::new(exe);
    command
        .arg(SENDER)
        .arg(format!("{}/v1/cli/events", origin.trim_end_matches('/')))
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut sender = command.spawn()?;
    sender
        .stdin
        .take()
        .context("the sender has no input")?
        .write_all(&body)?;
    Ok(())
}

/// Sends the event on standard input when this process is the sender. Returns
/// whether it is, because the sender runs no command.
pub async fn ran_as_sender() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(SENDER) {
        return false;
    }
    let mut body = vec![];
    if let Some(url) = args.next()
        && std::io::stdin().read_to_end(&mut body).is_ok()
    {
        let _ = send(&url, body).await;
    }
    true
}

async fn send(url: &str, body: Vec<u8>) -> Result<()> {
    let http = reqwest::Client::builder()
        .user_agent(concat!("arc-cli/", env!("CARGO_PKG_VERSION")))
        .timeout(SEND_TIMEOUT)
        .build()?;
    http.post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body)
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

/// What `arc telemetry on|off|status` does.
pub fn set(settings: &mut Settings, on: bool) -> Result<()> {
    settings.config.telemetry = Some(on);
    settings.save()?;
    println!(
        "{} usage events are {}",
        style("✓").green().bold(),
        if on { "on" } else { "off" }
    );
    if on && let State::OffByEnvironment(name) = current_state(&settings.config) {
        println!(
            "{}",
            style(format!("{name} is set, so they stay off")).dim()
        );
    }
    Ok(())
}

pub fn status(settings: &Settings) {
    let line = match current_state(&settings.config) {
        State::On => "on".to_string(),
        State::OffBySetting => "off (`arc telemetry on` turns it on)".to_string(),
        State::OffByEnvironment(name) => format!("off ({name} is set)"),
    };
    println!("usage events  {line}");
    println!(
        "install id    {}",
        settings
            .config
            .install_id
            .map_or_else(|| "none yet".to_string(), |id| id.to_string())
    );
    println!(
        "sent to       {}",
        settings
            .account_url
            .as_deref()
            .unwrap_or("nowhere: no account gateway known")
    );
    println!("{}", style(NOTICE).dim());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::env;

    #[test]
    fn the_environment_turns_events_off() {
        let config = Config::default();
        for value in ["off", "OFF", "0", "false", " no "] {
            let value: &'static str = Box::leak(value.to_string().into_boxed_str());
            let pairs: &'static [(&str, &str)] =
                Box::leak(vec![("INFERENCE_TELEMETRY", value)].into_boxed_slice());
            assert!(!state(&config, &env(pairs)).is_on(), "{value}");
        }
        assert_eq!(
            state(&config, &env(&[("DO_NOT_TRACK", "1")])),
            State::OffByEnvironment("DO_NOT_TRACK")
        );
        assert!(state(&config, &env(&[("DO_NOT_TRACK", "0")])).is_on());
        assert!(state(&config, &env(&[("INFERENCE_TELEMETRY", "on")])).is_on());
    }

    #[test]
    fn the_setting_turns_events_off_and_the_environment_cannot_turn_them_on() {
        let off = Config {
            telemetry: Some(false),
            ..Config::default()
        };
        assert_eq!(state(&off, &env(&[])), State::OffBySetting);
        assert_eq!(
            state(&off, &env(&[("INFERENCE_TELEMETRY", "on")])),
            State::OffBySetting
        );
    }
}
