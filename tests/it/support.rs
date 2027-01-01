//! A fake exchange, fake tool programs and a home directory for one test.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// The models that the fake exchange lists: id, window, whether it takes tools.
pub const MODELS: [(&str, u64, bool); 4] = [
    ("architect.auto", 0, true),
    ("byok-bedrock/claude-opus-5-5", 200_000, true),
    ("gpt-5", 400_000, true),
    ("no-tools", 8_000, false),
];

/// The start of a model name that the fake exchange does not provide.
pub const UNKNOWN_MODEL: &str = "no-such-model";

pub struct World {
    pub dir: TempDir,
    pub base_url: String,
}

impl World {
    pub fn new() -> Self {
        let dir = TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join("bin")).unwrap();
        std::fs::create_dir_all(dir.path().join("record")).unwrap();
        let base_url = serve(dir.path().join("site"));
        Self { dir, base_url }
    }

    pub fn home(&self) -> &Path {
        self.dir.path()
    }

    /// A program on `PATH` that records its arguments and the environment
    /// variables that tools read their settings from.
    pub fn fake_tool(&self, program: &str) {
        self.fake_tool_version(program, "1.0.0");
    }

    /// Like [`Self::fake_tool`], for a program that answers `--version`
    /// with `version`.
    pub fn fake_tool_version(&self, program: &str, version: &str) {
        let path = self.dir.path().join("bin").join(program);
        std::fs::write(
            &path,
            format!(
                "#!/bin/sh\n\
                 if [ \"$1\" = --version ]; then echo \"{program} v{version}\"; exit 0; fi\n"
            ) + "\
             printf '%s\\n' \"$@\" > \"$RECORD/args\"\n\
             env > \"$RECORD/env\"\n\
             printf '%s' \"$OPENCODE_CONFIG_CONTENT\" > \"$RECORD/opencode_config\"\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A tool that keeps what Claude Code reads, runs the shell commands in
    /// `$DURING`, and sends the prompt in `$SEND_PROMPT` to the address it was
    /// given, as Claude Code would. `claude auth status` prints `$AUTH_STATUS`.
    pub fn fake_claude(&self) {
        let path = self.dir.path().join("bin").join("claude");
        std::fs::write(
            &path,
            "#!/bin/sh\n\
             case \" $* \" in *' auth status '*) printf '%s' \"$AUTH_STATUS\"; exit 0;; esac\n\
             env > \"$RECORD/env\"\n\
             printf '%s' \"$ANTHROPIC_CUSTOM_HEADERS\" > \"$RECORD/claude_headers\"\n\
             printf '%s' \"$ANTHROPIC_BASE_URL\" > \"$RECORD/claude_base\"\n\
             printf '%s' \"$ANTHROPIC_AUTH_TOKEN\" > \"$RECORD/claude_token\"\n\
             printf '%s' \"$ANTHROPIC_MODEL\" > \"$RECORD/claude_model\"\n\
             eval \"$DURING\"\n\
             if [ -n \"$SEND_PROMPT\" ]; then\n\
               curl -s -o \"$RECORD/answer\" -w '%{http_code}' -X POST \"$ANTHROPIC_BASE_URL/v1/messages\" \
                 -H 'content-type: application/json' -H 'x-api-key: sk-test' \
                 -d \"{\\\"model\\\":\\\"opus\\\",\\\"messages\\\":[{\\\"role\\\":\\\"user\\\",\\\"content\\\":\\\"$SEND_PROMPT\\\"}]}\" \
                 > \"$RECORD/status\"\n\
             fi\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// The `arc` command with the environment of this world and no arguments.
    pub fn arc(&self) -> Command {
        let path = format!("{}:/usr/bin:/bin", self.dir.path().join("bin").display());
        let mut command = Command::new(env!("CARGO_BIN_EXE_arc"));
        // A folder of the world, so that a project file above the checkout
        // of the person who runs the tests does not change the run.
        command
            .current_dir(self.dir.path())
            .env_clear()
            .env("PATH", path)
            .env("HOME", self.home())
            .env("ARCHITECT_BASE_URL", &self.base_url)
            .env("ARCHITECT_API_KEY", "sk-test")
            .env("RECORD", self.dir.path().join("record"));
        command
    }

    /// Runs `arc run <tool> <args>`.
    pub fn run(&self, tool: &str, args: &[&str]) -> Output {
        self.arc().arg("run").arg(tool).args(args).output().unwrap()
    }

    /// A folder inside this world, for a project link.
    pub fn folder(&self, name: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    /// The saved prompts of a project, as the queue file holds them.
    pub fn queue(&self, slug: &str) -> String {
        let path = self
            .home()
            .join(".config/arc/record")
            .join(slug)
            .join("queue.jsonl");
        std::fs::read_to_string(path).unwrap_or_default()
    }

    /// What a person did once: read the notice and type yes.
    pub fn give_consent(&self, slug: &str) {
        let dir = self.home().join(".config/arc/record").join(slug);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("consent.json"),
            format!(r#"{{"project":"{slug}","notice":2,"at":1}}"#),
        )
        .unwrap();
    }

    pub fn recorded(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.path().join("record").join(name))
            .unwrap_or_else(|_| panic!("the tool wrote no {name}"))
    }

    pub fn args(&self) -> Vec<String> {
        self.recorded("args").lines().map(str::to_string).collect()
    }

    pub fn home_file(&self, relative: &str) -> String {
        let path: PathBuf = self.home().join(relative);
        std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("no file {}", path.display()))
    }

    /// The value of `name` in the environment of the tool, or `None` when the
    /// tool did not get the variable.
    pub fn tool_env(&self, name: &str) -> Option<String> {
        self.recorded("env")
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{name}=")).map(str::to_string))
    }
}

/// Answers `GET /v1/models` and `POST /v1/messages`, and refuses the rest. A
/// message gets a job id, as the exchange gives. A file in `site` is served at
/// its path.
fn serve(site: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let site = site.clone();
            std::thread::spawn(move || answer(&mut stream, &site));
        }
    });
    url
}

/// Reads one request, the body too, and answers it.
fn answer(stream: &mut std::net::TcpStream, site: &Path) {
    let mut request = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let read = stream.read(&mut buffer).unwrap_or(0);
        request.extend_from_slice(&buffer[..read]);
        let text = String::from_utf8_lossy(&request).to_string();
        let Some(end) = text.find("\r\n\r\n") else {
            if read == 0 {
                return;
            }
            continue;
        };
        let length = text[..end]
            .lines()
            .find_map(|line| {
                line.to_lowercase()
                    .strip_prefix("content-length:")
                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
            })
            .unwrap_or(0);
        if request.len() >= end + 4 + length || read == 0 {
            break;
        }
    }
    let request = String::from_utf8_lossy(&request);
    if request.contains(" /v1/exchange/session-keys") {
        let line = request.lines().next().unwrap_or_default();
        let mut log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(site.with_file_name("session_keys"))
            .unwrap();
        writeln!(log, "{line}").unwrap();
    }
    if let Some(path) = request.strip_prefix("GET /cli/")
        && let Some((path, _)) = path.split_once(' ')
        && let Ok(file) = std::fs::read(site.join("cli").join(path))
    {
        let kind = if file.starts_with(b"<!doctype html>") {
            "text/html; charset=utf-8"
        } else {
            "application/octet-stream"
        };
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            file.len()
        );
        let _ = stream.write_all(&file);
        return;
    }
    if request.starts_with("GET /v1/models") && site.with_file_name("slow_models").exists() {
        let started = || site.with_file_name("record").join("env").exists();
        let order = if soon(started) { "tool" } else { "list" };
        std::fs::write(site.with_file_name("first"), order).unwrap();
    }
    if request.starts_with("GET /v1/exchange/receipts?") {
        std::fs::write(site.with_file_name("receipt_read"), "").unwrap();
    }
    if request.starts_with("DELETE /v1/exchange/session-keys/")
        && site.with_file_name("slow_revoke").exists()
    {
        let asked = || site.with_file_name("receipt_read").exists();
        let order = if soon(asked) { "together" } else { "in turn" };
        std::fs::write(site.with_file_name("revoke_and_receipt"), order).unwrap();
    }
    let (status, extra, body) = if request.starts_with("GET /v1/models") {
        ("200 OK", "", models_json())
    } else if request.starts_with("POST /v1/exchange/dry-run") {
        dry_run(&request)
    } else if request.starts_with("POST /v1/exchange/session-keys ")
        && site.with_file_name("makes_session_keys").exists()
    {
        (
            "201 Created",
            "",
            r#"{"key_id":"child","api_key":"sk-child","expires_at":"2026-11-07T00:00:00Z"}"#
                .to_string(),
        )
    } else if request.starts_with("GET /v1/exchange/receipts?")
        && site.with_file_name("makes_session_keys").exists()
    {
        ("200 OK", "", receipts(&request))
    } else if request.starts_with("DELETE /v1/exchange/session-keys/") {
        ("204 No Content", "", String::new())
    } else if request.starts_with("POST /v1/messages") {
        (
            "200 OK",
            "x-architect-job-id: job-7\r\n",
            "{\"id\":\"msg\"}".to_string(),
        )
    } else {
        ("404 Not Found", "", "{}".to_string())
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\n{extra}content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// Waits up to 2 seconds for `done`. `arc` uses its saved model list after 3
/// seconds, so this reads the clock: a count of short sleeps can take much
/// longer on a busy Mac.
fn soon(done: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(2);
    while !done() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    done()
}

/// Two pages of one job each for the session key. Another person of the
/// workspace made a third job, which only a read with no key id gives.
fn receipts(request: &str) -> String {
    let query = request.lines().next().unwrap_or_default();
    let job = |id: &str| {
        serde_json::json!({
            "job_id": id,
            "created_at": "2026-01-01T00:00:00Z",
            "outcome": "settled",
            "buyer_charge_usd": 0.25,
            "requested_model": "gpt-oss-120b",
        })
    };
    let page = if !query.contains("key_id=child") {
        serde_json::json!({ "receipts": [job("1"), job("2"), job("of-another-person")] })
    } else if query.contains("cursor=next") {
        serde_json::json!({ "receipts": [job("1")] })
    } else {
        serde_json::json!({ "receipts": [job("2")], "next_cursor": "next" })
    };
    page.to_string()
}

/// The fake exchange provides every model except one whose name starts with
/// [`UNKNOWN_MODEL`].
fn dry_run(request: &str) -> (&'static str, &'static str, String) {
    let body = request.split_once("\r\n\r\n").map_or("", |(_, body)| body);
    let model = serde_json::from_str::<serde_json::Value>(body).unwrap_or_default()["model"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    if model.starts_with(UNKNOWN_MODEL) {
        let error = serde_json::json!({ "error": {
            "message": format!("{model} is not provided by Architect Inference."),
            "code": "model_not_found",
        }});
        ("404 Not Found", "", error.to_string())
    } else {
        ("200 OK", "", "{}".to_string())
    }
}

fn models_json() -> String {
    let data: Vec<_> = MODELS
        .iter()
        .map(|(id, window, tools)| {
            serde_json::json!({
                "id": id,
                "match_type": "exact",
                "max_input_tokens": window,
                "max_tokens": 8192,
                "supported_parameters": if *tools { vec!["tools", "text"] } else { vec!["text"] },
            })
        })
        .collect();
    serde_json::json!({ "data": data }).to_string()
}
