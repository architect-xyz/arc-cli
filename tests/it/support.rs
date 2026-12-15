//! A fake exchange, fake tool programs and a home directory for one test.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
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
        Self {
            dir,
            base_url: serve(),
        }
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
/// message gets a job id, as the exchange gives.
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            std::thread::spawn(move || answer(&mut stream));
        }
    });
    url
}

/// Reads one request, the body too, and answers it.
fn answer(stream: &mut std::net::TcpStream) {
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
    let (status, extra, body) = if request.starts_with("GET /v1/models") {
        ("200 OK", "", models_json())
    } else if request.starts_with("POST /v1/exchange/dry-run") {
        dry_run(&request)
    } else if request.starts_with("POST /v1/orders/") {
        let error = serde_json::json!({ "error": {
            "message": "order ord_done is completed and cannot be cancelled",
            "code": "order_not_cancellable",
        }});
        ("409 Conflict", "", error.to_string())
    } else if request.starts_with("POST /v1/orders") || request.starts_with("GET /v1/orders") {
        orders(&request)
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

/// A placed order echoes the model and the cap of the body. Like the
/// exchange, the fake refuses an order with no idempotency key.
fn orders(request: &str) -> (&'static str, &'static str, String) {
    let (head, body) = request.split_once("\r\n\r\n").unwrap_or((request, ""));
    let body = serde_json::from_str::<serde_json::Value>(body).unwrap_or_default();
    let mut order = serde_json::json!({
        "id": "ord_1", "object": "order", "status": "resting", "model": "gpt-5",
        "created_at": 1_765_000_000, "expires_at": 1_765_003_600,
        "cap_nanos": 20_000_000, "lowest_cap_nanos": 26_000_000, "attempts": 0,
    });
    if head.starts_with("GET") {
        return (
            "200 OK",
            "",
            serde_json::json!({ "data": [order], "limit": 25 }).to_string(),
        );
    }
    if !head.to_lowercase().contains("\r\nidempotency-key:") {
        let error = serde_json::json!({ "error": {
            "message": "send an idempotency key",
            "code": "idempotency_key_required",
        }});
        return ("400 Bad Request", "", error.to_string());
    }
    order["model"] = body["request"]["model"].clone();
    order["cap_nanos"] = ((body["request"]["exchange"]["cap_usd"]
        .as_f64()
        .unwrap_or(0.0)
        * 1e9)
        .round() as i64)
        .into();
    ("200 OK", "", order.to_string())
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
