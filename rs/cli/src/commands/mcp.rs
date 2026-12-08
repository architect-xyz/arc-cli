//! `arc mcp`: connect an agent to the MCP server of the exchange, and run
//! the stdio bridge for an agent that cannot sign in with the browser.

use super::{BrowserLogin, login_browser};
use crate::claude_home;
use crate::config::Settings;
use crate::ui::interactive;
use anyhow::{Context, Result, anyhow, bail};
use console::style;
use serde_json::{Map, Value, json};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

/// The name of the server in the settings of each agent.
pub const SERVER: &str = "architect";

/// The name before the rename. A setup removes an entry of this name, so the
/// agent does not list the server twice.
const LEGACY_SERVER: &str = "liquid";

/// An agent that can load an MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Client {
    #[value(alias = "claude")]
    ClaudeCode,
    Codex,
    Cursor,
    Opencode,
}

/// How the agent reaches the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    /// The agent calls the exchange itself and signs in with the browser.
    Remote,
    /// The agent starts `arc mcp serve`, which uses the saved key.
    Stdio,
}

/// What `arc mcp <agent>` does for one agent.
#[derive(Debug, PartialEq)]
enum Step {
    /// Runs the command of the agent.
    Run(Vec<String>),
    /// Sets one entry in a JSON settings file.
    Json {
        path: PathBuf,
        section: &'static str,
        entry: Value,
    },
}

pub fn mcp_url(base_url: &str) -> String {
    format!("{}/mcp", base_url.trim_end_matches('/'))
}

/// Whether a program of that name is in a directory of `PATH`.
pub(crate) fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

fn read_json(path: PathBuf) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

impl Client {
    pub const ALL: [Client; 4] = [Self::ClaudeCode, Self::Codex, Self::Cursor, Self::Opencode];

    pub fn label(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
            Self::Opencode => "OpenCode",
        }
    }

    /// The word that names the agent in `arc mcp <word>`.
    pub fn word(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            other => other.program(),
        }
    }

    /// Whether the agent is on this machine. Cursor and OpenCode also count
    /// when their settings folder exists, because their program may not be in
    /// `PATH`.
    pub fn installed(self, home: &Path) -> bool {
        on_path(self.program())
            || match self {
                Self::Cursor => home.join(".cursor").is_dir(),
                Self::Opencode => home.join(".config/opencode").is_dir(),
                Self::ClaudeCode | Self::Codex => false,
            }
    }

    /// Whether the settings of the agent already hold the server. It reads the
    /// files and starts no program, because the agents check a server's health
    /// when asked.
    pub fn is_added(self, home: &Path) -> bool {
        match self {
            Self::ClaudeCode => read_json(home.join(".claude.json"))
                .is_some_and(|v| v["mcpServers"][SERVER].is_object()),
            Self::Codex => std::fs::read_to_string(home.join(".codex/config.toml"))
                .is_ok_and(|t| t.lines().any(|l| l.trim() == "[mcp_servers.architect]")),
            Self::Cursor | Self::Opencode => {
                let (path, section) = self.json_target(home).expect("has a file");
                read_json(path).is_some_and(|v| v[section][SERVER].is_object())
            }
        }
    }

    fn program(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::Opencode => "opencode",
        }
    }

    fn json_target(self, home: &Path) -> Option<(PathBuf, &'static str)> {
        match self {
            Self::Cursor => Some((home.join(".cursor/mcp.json"), "mcpServers")),
            Self::Opencode => Some((home.join(".config/opencode/opencode.json"), "mcp")),
            Self::ClaudeCode | Self::Codex => None,
        }
    }

    fn add(self, url: &str, transport: Transport, home: &Path) -> Step {
        let words = |parts: &[&str]| parts.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        let bridge = ["arc", "mcp", "serve"];
        match (self, transport) {
            (Self::ClaudeCode, Transport::Remote) => Step::Run(words(&[
                "claude",
                "mcp",
                "add",
                "--scope",
                "user",
                "--transport",
                "http",
                SERVER,
                url,
            ])),
            (Self::ClaudeCode, Transport::Stdio) => Step::Run(
                words(&["claude", "mcp", "add", "--scope", "user", SERVER, "--"])
                    .into_iter()
                    .chain(words(&bridge))
                    .collect(),
            ),
            (Self::Codex, Transport::Remote) => {
                Step::Run(words(&["codex", "mcp", "add", SERVER, "--url", url]))
            }
            (Self::Codex, Transport::Stdio) => Step::Run(
                words(&["codex", "mcp", "add", SERVER, "--"])
                    .into_iter()
                    .chain(words(&bridge))
                    .collect(),
            ),
            (Self::Cursor, transport) => {
                let (path, section) = self.json_target(home).expect("cursor has a file");
                let entry = match transport {
                    Transport::Remote => json!({ "url": url }),
                    Transport::Stdio => json!({ "command": "arc", "args": ["mcp", "serve"] }),
                };
                Step::Json {
                    path,
                    section,
                    entry,
                }
            }
            (Self::Opencode, transport) => {
                let (path, section) = self.json_target(home).expect("opencode has a file");
                let entry = match transport {
                    Transport::Remote => json!({ "type": "remote", "url": url, "enabled": true }),
                    Transport::Stdio => json!({
                        "type": "local",
                        "command": bridge,
                        "enabled": true,
                    }),
                };
                Step::Json {
                    path,
                    section,
                    entry,
                }
            }
        }
    }

    /// The step, and for Claude Code the same step for the config directory
    /// of `arc claude`, which keeps its own MCP servers.
    fn steps(self, step: Step, home: &Path) -> Vec<Step> {
        let arc = match (self, &step) {
            (Self::ClaudeCode, Step::Run(argv)) => Some(Step::Run(
                [
                    "env".to_string(),
                    format!(
                        "CLAUDE_CONFIG_DIR={}",
                        claude_home::config_dir(home).display()
                    ),
                ]
                .into_iter()
                .chain(argv.iter().cloned())
                .collect(),
            )),
            _ => None,
        };
        [step].into_iter().chain(arc).collect()
    }

    fn remove(self, home: &Path, name: &str) -> Step {
        let words = |parts: &[&str]| Step::Run(parts.iter().map(|p| p.to_string()).collect());
        match self {
            Self::ClaudeCode => words(&["claude", "mcp", "remove", "--scope", "user", name]),
            Self::Codex => words(&["codex", "mcp", "remove", name]),
            Self::Cursor | Self::Opencode => {
                let (path, section) = self.json_target(home).expect("has a file");
                Step::Json {
                    path,
                    section,
                    entry: Value::Null,
                }
            }
        }
    }
}

/// Sets or removes (`Null`) the entry of the server in a settings file, and
/// keeps every other setting. A file that is not plain JSON is not changed,
/// because rewriting it would lose its comments.
fn merge_json(text: Option<&str>, section: &str, entry: &Value) -> Result<String> {
    let mut root: Value = match text.map(str::trim).filter(|t| !t.is_empty()) {
        Some(text) => serde_json::from_str(text)
            .context("the file is not plain JSON (comments?): add the entry by hand")?,
        None => Value::Object(Map::new()),
    };
    let object = root
        .as_object_mut()
        .context("the file is not a JSON object")?;
    if entry.is_null() {
        if let Some(servers) = object.get_mut(section).and_then(Value::as_object_mut) {
            servers.remove(SERVER);
            servers.remove(LEGACY_SERVER);
        }
    } else {
        let servers = object
            .entry(section)
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .with_context(|| format!("`{section}` is not an object"))?;
        servers.remove(LEGACY_SERVER);
        servers.insert(SERVER.to_string(), entry.clone());
    }
    Ok(serde_json::to_string_pretty(&root)? + "\n")
}

pub(crate) fn home() -> Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var("HOME").context("HOME is not set")?,
    ))
}

fn show(step: &Step) -> String {
    match step {
        Step::Run(argv) => argv.join(" "),
        Step::Json {
            path,
            section,
            entry,
        } if entry.is_null() => format!("remove {section}.{SERVER} from {}", path.display()),
        Step::Json {
            path,
            section,
            entry,
        } => format!(
            "set {section}.{SERVER} in {}:\n{}",
            path.display(),
            serde_json::to_string_pretty(entry).unwrap_or_default()
        ),
    }
}

/// One line for what a step did.
fn summary(step: &Step) -> String {
    match step {
        Step::Run(argv) => argv.join(" "),
        Step::Json { path, section, .. } => format!("set {section}.{SERVER} in {}", path.display()),
    }
}

fn apply(client: Client, step: &Step) -> Result<()> {
    match step {
        Step::Run(argv) => {
            let (program, args) = argv.split_first().expect("a command has a program");
            let status = Command::new(program).args(args).status().map_err(|e| {
                anyhow!(
                    "cannot run `{program}`: {e}. Is {} installed?",
                    client.program()
                )
            })?;
            if !status.success() {
                bail!("`{}` failed", argv.join(" "));
            }
        }
        Step::Json {
            path,
            section,
            entry,
        } => {
            let old = std::fs::read_to_string(path).ok();
            let new = merge_json(old.as_deref(), section, entry)
                .with_context(|| format!("cannot update {}", path.display()))?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(path, new)
                .with_context(|| format!("cannot write {}", path.display()))?;
        }
    }
    Ok(())
}

/// Runs every step that connects the agent: checks that it is installed,
/// makes sure the stdio bridge has a key, replaces an older entry, and adds
/// the server.
pub async fn setup(
    settings: &mut Settings,
    client: Client,
    stdio: bool,
    print: bool,
) -> Result<()> {
    let transport = if stdio {
        Transport::Stdio
    } else {
        Transport::Remote
    };
    let home = home()?;
    let step = client.add(&mcp_url(&settings.base_url), transport, &home);
    if print {
        for step in client.steps(step, &home) {
            println!("{}", show(&step));
        }
        return Ok(());
    }
    let ok = |text: String| println!("  {} {text}", style("✓").green());
    println!("{} {}", style("Connecting").bold(), client.label());
    let found = client.installed(&home);
    match (&step, found) {
        (Step::Run(_), false) => bail!(
            "`{}` is not installed or not in PATH. Install {} and run this again.",
            client.program(),
            client.label()
        ),
        (Step::Json { .. }, false) => println!(
            "  {} {} not found; its settings file is written anyway",
            style("!").yellow(),
            client.label()
        ),
        _ => ok(format!("found {}", client.label())),
    }
    if stdio {
        if settings.api_key.is_none() && interactive() {
            println!("  no saved key: signing in with the browser");
            login_browser(
                settings,
                BrowserLogin {
                    write: false,
                    keys: false,
                    projects: false,
                    open_browser: true,
                    base_url: None,
                    account_url: None,
                    // None asks the sign-in flow to prompt for a label.
                    key_name: None,
                },
            )
            .await?;
        }
        settings.require_key()?;
        ok("saved key found".to_string());
    }
    if matches!(step, Step::Run(_)) {
        let removals = [SERVER, LEGACY_SERVER]
            .into_iter()
            .flat_map(|name| client.steps(client.remove(&home, name), &home));
        for remove in removals {
            let Step::Run(argv) = remove else { continue };
            let (program, args) = argv.split_first().expect("a command has a program");
            // A repeat setup must succeed: the agent refuses a name that is taken.
            let _ = Command::new(program)
                .args(args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    for step in client.steps(step, &home) {
        apply(client, &step)?;
        ok(format!("added `{SERVER}`: {}", summary(&step)));
    }
    match transport {
        Transport::Remote => println!(
            "\nStart {} and open its MCP list. It can list and run exchange tools. The first call to `{SERVER}` opens the browser to sign in.",
            client.label()
        ),
        Transport::Stdio => println!(
            "\nStart {}. It runs `arc mcp serve` and uses your saved key.",
            client.label()
        ),
    }
    Ok(())
}

pub fn remove(client: Client, print: bool) -> Result<()> {
    let home = home()?;
    let mut steps = client
        .steps(client.remove(&home, SERVER), &home)
        .into_iter();
    let plain = steps.next().expect("a removal has a step");
    // The directory of `arc claude` holds the server only after a setup
    // that knew of it.
    let arc = steps.filter(|_| arc_claude_has_server(&home));
    for step in [plain].into_iter().chain(arc) {
        if print {
            println!("{}", show(&step));
            continue;
        }
        apply(client, &step)?;
        println!("{} {}", style("removed").green(), show(&step));
    }
    Ok(())
}

fn arc_claude_has_server(home: &Path) -> bool {
    claude_home::holds_server(&claude_home::config_dir(home))
}

/// Shows each agent: connected, found but not connected, or not found.
pub fn status() {
    let Ok(home) = home() else { return };
    for client in Client::ALL {
        let state = if client.is_added(&home) {
            style("connected").green()
        } else if client.installed(&home) {
            style("not connected").yellow()
        } else {
            style("not found").dim()
        };
        println!("{:<22}{state}", client.label());
        if client == Client::ClaudeCode && claude_home::config_dir(&home).is_dir() {
            let state = if arc_claude_has_server(&home) {
                style("connected").green()
            } else {
                style("not connected").yellow()
            };
            println!("{:<22}{state}", "Claude Code (arc)");
        }
    }
    println!("\nConnect one with `arc mcp claude`, `codex`, `cursor` or `opencode`.");
}

pub fn url(settings: &Settings) {
    println!("{}", mcp_url(&settings.base_url));
}

/// Reads one JSON-RPC message per line from stdin, sends each to the server
/// with the saved key, and writes each reply as one line to stdout. Nothing
/// else goes to stdout, because the agent parses it.
pub async fn serve(settings: &Settings) -> Result<()> {
    if std::io::stdin().is_terminal() {
        bail!(
            "this command is the bridge that an agent starts, and it waits for messages on stdin. \
             To connect an agent, run `arc mcp claude`, `arc mcp codex`, `arc mcp cursor` or `arc mcp opencode`."
        );
    }
    let key = crate::key_check::checked_key(settings).await?.to_string();
    let url = mcp_url(&settings.base_url);
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .build()?;
    let (out, mut replies) = mpsc::unbounded_channel::<String>();
    let writer = tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(line) = replies.recv().await {
            if stdout.write_all(line.as_bytes()).await.is_err()
                || stdout.write_all(b"\n").await.is_err()
                || stdout.flush().await.is_err()
            {
                break;
            }
        }
    });
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let (http, url, key, out) = (http.clone(), url.clone(), key.clone(), out.clone());
        tokio::spawn(async move { relay(&http, &url, &key, &line, &out).await });
    }
    drop(out);
    writer.await?;
    Ok(())
}

/// Sends one message and writes each line of the answer to `out`. A
/// notification has no answer.
async fn relay(
    http: &reqwest::Client,
    url: &str,
    key: &str,
    message: &str,
    out: &mpsc::UnboundedSender<String>,
) {
    let id = serde_json::from_str::<Value>(message)
        .ok()
        .and_then(|m| m.get("id").cloned());
    let send = |line: Option<String>| {
        if let Some(line) = line {
            let _ = out.send(line);
        }
    };
    match answer(http, url, key, message, id.as_ref(), out).await {
        Answer::Done => {}
        Answer::Line(line) => send(line),
        Answer::Failed(text) => send(failure(id.as_ref(), text)),
    }
}

/// What remains to write after a request.
enum Answer {
    /// The stream wrote every line already.
    Done,
    /// One line, or nothing for a notification.
    Line(Option<String>),
    /// A JSON-RPC error with this text, when the message has an id.
    Failed(String),
}

fn failure(id: Option<&Value>, text: String) -> Option<String> {
    id.map(|id| {
        json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": text } })
            .to_string()
    })
}

async fn answer(
    http: &reqwest::Client,
    url: &str,
    key: &str,
    message: &str,
    id: Option<&Value>,
    out: &mpsc::UnboundedSender<String>,
) -> Answer {
    let response = http
        .post(url)
        .bearer_auth(key)
        .header("accept", "application/json, text/event-stream")
        .header("content-type", "application/json")
        .body(message.to_string())
        .send()
        .await;
    let response = match response {
        Ok(r) => r,
        Err(e) => {
            eprintln!("arc mcp serve: {e}");
            return Answer::Failed(format!("cannot reach the exchange: {e}"));
        }
    };
    let status = response.status();
    if status.is_success() && is_event_stream(&response) {
        return relay_stream(response, id, out).await;
    }
    let body = response.text().await.unwrap_or_default();
    if body.trim().is_empty() {
        return if status.is_success() {
            Answer::Line(None)
        } else {
            Answer::Failed(format!("the exchange answered HTTP {}", status.as_u16()))
        };
    }
    match serde_json::from_str::<Value>(&body) {
        Ok(value) if value.get("jsonrpc").is_some() => Answer::Line(Some(value.to_string())),
        Ok(value) => Answer::Failed(refusal(&value, status.as_u16())),
        Err(_) => Answer::Failed(format!("the exchange answered HTTP {}", status.as_u16())),
    }
}

fn is_event_stream(response: &reqwest::Response) -> bool {
    response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"))
}

/// Writes each message of an event stream as it arrives. The server sends a
/// stream for a tool call that asks for progress: the progress notifications,
/// then the result. A stream that ends before the result is a failure, because
/// the agent waits for an answer to its id.
async fn relay_stream(
    mut response: reqwest::Response,
    id: Option<&Value>,
    out: &mpsc::UnboundedSender<String>,
) -> Answer {
    let mut decoder = EventDecoder::default();
    let mut answered = false;
    let mut forward = |message: Value| {
        answered |= id.is_some() && message.get("id") == id;
        let _ = out.send(message.to_string());
    };
    loop {
        match response.chunk().await {
            Ok(Some(bytes)) => decoder.push(&bytes).into_iter().for_each(&mut forward),
            Ok(None) => break,
            Err(e) => {
                eprintln!("arc mcp serve: {e}");
                break;
            }
        }
    }
    decoder.finish().into_iter().for_each(&mut forward);
    if answered || id.is_none() {
        Answer::Done
    } else {
        Answer::Failed("the exchange ended the stream before the answer".to_string())
    }
}

/// Reads server-sent events from chunks of bytes and returns the JSON of each
/// event's data. A chunk can end in the middle of a line.
#[derive(Default)]
struct EventDecoder {
    pending: Vec<u8>,
    data: Vec<String>,
}

impl EventDecoder {
    fn push(&mut self, bytes: &[u8]) -> Vec<Value> {
        self.pending.extend_from_slice(bytes);
        let mut messages = vec![];
        while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                messages.extend(self.dispatch());
            } else if let Some(data) = line.strip_prefix("data:") {
                self.data
                    .push(data.strip_prefix(' ').unwrap_or(data).to_string());
            }
        }
        messages
    }

    /// The last event, when the stream ends without a blank line after it.
    fn finish(mut self) -> Vec<Value> {
        self.push(b"\n\n")
    }

    fn dispatch(&mut self) -> Option<Value> {
        if self.data.is_empty() {
            return None;
        }
        let text = std::mem::take(&mut self.data).join("\n");
        serde_json::from_str(&text).ok()
    }
}

/// The text of a refusal that is not a JSON-RPC message, such as a bad key.
fn refusal(body: &Value, status: u16) -> String {
    match body.pointer("/error/message").and_then(Value::as_str) {
        Some(message) => format!("the exchange refused the request (HTTP {status}): {message}"),
        None => format!("the exchange answered HTTP {status}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_code_also_gets_the_server_in_the_arc_directory() {
        let home = Path::new("/h");
        let client = Client::ClaudeCode;
        let steps = client.steps(client.remove(home, SERVER), home);
        let shown: Vec<String> = steps.iter().map(show).collect();
        assert_eq!(
            shown,
            [
                "claude mcp remove --scope user architect",
                "env CLAUDE_CONFIG_DIR=/h/.config/arc/claude claude mcp remove --scope user architect",
            ]
        );
        let codex = Client::Codex;
        assert_eq!(codex.steps(codex.remove(home, SERVER), home).len(), 1);
    }

    #[test]
    fn a_stdio_add_runs_the_bridge_and_holds_no_key() {
        let home = Path::new("/h");
        for client in [
            Client::ClaudeCode,
            Client::Codex,
            Client::Cursor,
            Client::Opencode,
        ] {
            let text = format!(
                "{:?}",
                client.add("https://x.test/mcp", Transport::Stdio, home)
            );
            assert!(text.contains("serve"), "{client:?}");
            assert!(!text.to_lowercase().contains("bearer"), "{client:?}");
        }
    }

    #[test]
    fn a_missing_file_is_created_and_a_removal_leaves_the_rest() {
        let entry = json!({ "url": "u" });
        let created = merge_json(None, "mcp", &entry).unwrap();
        let removed: Value =
            serde_json::from_str(&merge_json(Some(&created), "mcp", &Value::Null).unwrap())
                .unwrap();
        assert_eq!(removed, json!({ "mcp": {} }));
    }

    #[test]
    fn a_file_with_comments_is_refused() {
        let old = "{ // mine\n \"mcp\": {} }";
        assert!(merge_json(Some(old), "mcp", &json!({})).is_err());
    }

    #[test]
    fn a_client_is_added_when_its_settings_name_the_server() {
        let dir = std::env::temp_dir().join(format!("architect-mcp-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".cursor")).unwrap();
        assert!(!Client::Cursor.is_added(&dir));
        let Step::Json {
            path,
            section,
            entry,
        } = Client::Cursor.add("u", Transport::Remote, &dir)
        else {
            panic!("cursor uses a file");
        };
        std::fs::write(path, merge_json(None, section, &entry).unwrap()).unwrap();
        assert!(Client::Cursor.is_added(&dir));
        assert!(Client::Cursor.installed(&dir));
        std::fs::write(
            dir.join(".claude.json"),
            r#"{"mcpServers":{"architect":{}}}"#,
        )
        .unwrap();
        assert!(Client::ClaudeCode.is_added(&dir));
        std::fs::create_dir_all(dir.join(".codex")).unwrap();
        std::fs::write(
            dir.join(".codex/config.toml"),
            "[mcp_servers.architect]\nurl = \"u\"\n",
        )
        .unwrap();
        assert!(Client::Codex.is_added(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_refusal_that_is_not_json_rpc_names_the_reason() {
        let body =
            json!({ "error": { "code": "invalid_api_key", "message": "unknown credential" } });
        assert_eq!(
            refusal(&body, 401),
            "the exchange refused the request (HTTP 401): unknown credential"
        );
        assert_eq!(refusal(&json!({}), 502), "the exchange answered HTTP 502");
    }

    /// The server answers a tool call that asks for progress as an event
    /// stream. The bridge once read such a body as JSON and reported
    /// "the exchange answered HTTP 200".
    #[test]
    fn an_event_stream_gives_each_message_on_its_own_line() {
        let progress =
            r#"{"jsonrpc":"2.0","method":"notifications/progress","params":{"progress":1}}"#;
        let result = r#"{"jsonrpc":"2.0","id":7,"result":{"content":[]}}"#;
        let body =
            format!("event: message\r\ndata: {progress}\r\n\r\nevent: message\ndata: {result}");
        let (head, tail) = body.as_bytes().split_at(30);
        let mut decoder = EventDecoder::default();
        let mut messages = decoder.push(head);
        messages.extend(decoder.push(tail));
        messages.extend(decoder.finish());
        assert_eq!(
            messages,
            [
                serde_json::from_str::<Value>(progress).unwrap(),
                serde_json::from_str::<Value>(result).unwrap()
            ]
        );
    }
}
