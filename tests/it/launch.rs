//! What each tool receives when `arc` starts it.

use crate::support::{UNKNOWN_MODEL, World};
use serde_json::{Value, json};

fn started(world: &World, tool: &str, args: &[&str]) {
    let output = world.run(tool, args);
    assert!(
        output.status.success(),
        "{tool} did not start: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn opencode_lists_every_chat_model_of_the_exchange() {
    let world = World::new();
    world.fake_tool("opencode");
    started(&world, "opencode", &[]);
    let config: Value = serde_json::from_str(&world.recorded("opencode_config")).unwrap();
    let models = config["provider"]["architect"]["models"]
        .as_object()
        .unwrap();
    let mut ids: Vec<_> = models.keys().map(String::as_str).collect();
    ids.sort();
    assert_eq!(
        ids,
        ["architect.auto", "byok-bedrock/claude-opus-5-5", "gpt-5"],
        "the model without tool calls is left out"
    );
    assert_eq!(models["gpt-5"]["limit"]["context"], 400_000);
}

#[test]
fn opencode_2_runs_a_server_with_the_key_of_this_run() {
    let world = World::new();
    world.fake_tool_version("opencode", "2.4.1");
    started(&world, "opencode", &["--continue"]);
    assert_eq!(world.recorded("args"), "--standalone\n--continue\n");

    started(&world, "opencode", &["--server=http://x.test"]);
    assert_eq!(world.recorded("args"), "--server=http://x.test\n");

    world.fake_tool_version("opencode", "1.14.3");
    started(&world, "opencode", &[]);
    assert_eq!(world.recorded("args"), "\n", "OpenCode 1 has no such flag");
}

#[test]
fn opencode_2_reads_the_model_list_of_the_exchange() {
    let world = World::new();
    let config = |version: &str| -> Value {
        world.fake_tool_version("opencode", version);
        started(&world, "opencode", &[]);
        serde_json::from_str(&world.recorded("opencode_config")).unwrap()
    };
    let old = config("1.14.3");
    assert!(
        old.get("providers").is_none(),
        "OpenCode 1 has no discovery"
    );
    let new = config("2.6.0");
    assert!(new.get("provider").is_none());
    for key in ["model", "instructions", "mcp"] {
        assert_eq!(new[key], old[key], "{key}");
    }

    let (before, after) = (
        &old["provider"]["architect"],
        &new["providers"]["architect"],
    );
    assert_eq!(
        after["discovery"],
        json!({ "format": "openrouter", "path": "/v1/openrouter/models?feature=tools" })
    );
    assert_eq!(after["settings"]["baseURL"], before["options"]["baseURL"]);
    assert_eq!(after["settings"]["apiKey"], "{env:ARCHITECT_API_KEY}");
    assert_eq!(after["headers"], before["options"]["headers"]);
    let models = after["models"].as_object().unwrap();
    assert_eq!(models.len(), before["models"].as_object().unwrap().len());
    assert_eq!(models["gpt-5"]["limit"], before["models"]["gpt-5"]["limit"]);
    assert_eq!(
        models["gpt-5"]["capabilities"],
        before["models"]["gpt-5"]["modalities"]
    );
}

#[test]
fn opencode_sends_the_saved_rules_for_every_model() {
    let world = World::new();
    world.fake_tool("opencode");
    std::fs::create_dir_all(world.home().join(".config/liquid")).unwrap();
    std::fs::write(
        world.home().join(".config/liquid/config.toml"),
        "rules = '{\"retention_policy\":\"allowed\"}'\n",
    )
    .unwrap();
    started(&world, "opencode", &[]);
    let config: Value = serde_json::from_str(&world.recorded("opencode_config")).unwrap();
    assert_eq!(
        config["provider"]["architect"]["options"]["headers"]["x-architect-rules"],
        r#"{"retention_policy":"allowed"}"#
    );
}

#[test]
fn crush_adds_every_chat_model_of_the_exchange() {
    let world = World::new();
    world.fake_tool("crush");
    started(&world, "crush", &[]);
    let rc = world.home_file(".config/arc/crush/crushrc");
    assert_eq!(rc.matches("model add ").count(), 3);
    assert!(rc.contains("model add 'architect/gpt-5' --name 'gpt-5' --context-window 400000"));
    assert!(!rc.contains("no-tools"));
}

#[test]
fn grok_build_declares_every_chat_model_of_the_exchange() {
    let world = World::new();
    world.fake_tool("grok");
    started(&world, "grok-build", &[]);
    let config = world.home_file(".arc/grok/config.toml");
    assert!(config.contains("[model.\"gpt-5\"]"));
    assert!(!config.contains("no-tools"));
}

#[test]
fn a_resume_option_reaches_each_tool_that_has_one() {
    for (tool, program, expected) in [
        ("opencode", "opencode", vec!["--continue"]),
        ("crush", "crush", vec!["--continue"]),
        ("claude-code", "claude", vec!["--continue"]),
        ("pi", "pi", vec!["--continue"]),
        ("codex", "codex", vec!["resume", "--last"]),
        ("openhands-cli", "openhands", vec!["--resume", "--last"]),
        ("grok-build", "grok", vec!["--continue"]),
        ("hermes-agent", "hermes", vec!["--continue"]),
        ("goose", "goose", vec!["--resume"]),
        ("freehand", "freehand", vec!["--continue"]),
        ("qwen-code", "qwen", vec!["--continue"]),
        ("mistral-vibe", "vibe", vec!["--continue"]),
        ("kilo", "kilo", vec!["--continue"]),
        ("kimi-cli", "kimi", vec!["--continue"]),
        ("aider", "aider", vec!["--restore-chat-history"]),
        ("open-interpreter", "interpreter", vec!["resume", "--last"]),
        ("codewhale", "codewhale", vec!["--continue"]),
        ("deepagents", "dcode", vec!["--resume"]),
    ] {
        let world = World::new();
        world.fake_tool(program);
        started(&world, tool, &expected);
        let args = world.args();
        assert!(
            args.windows(expected.len()).any(|w| w == expected),
            "{tool} got {args:?}"
        );
    }
}

#[test]
fn flags_that_arc_does_not_own_reach_the_tool_in_order() {
    let world = World::new();
    world.fake_tool("claude");
    started(
        &world,
        "claude-code",
        &["--add-dir=src", "--yolo", "-p", "hi"],
    );
    let args = world.args();
    let tail: Vec<_> = args
        .iter()
        .rev()
        .take(4)
        .rev()
        .map(String::as_str)
        .collect();
    assert_eq!(tail, ["--add-dir=src", "--yolo", "-p", "hi"]);
}

#[test]
fn a_worktree_flag_after_an_unknown_flag_reaches_the_tool() {
    let world = World::new();
    world.fake_tool("claude");
    started(
        &world,
        "claude-code",
        &["--yolo", "--worktree", "tree", "-p", "hi"],
    );
    let args = world.args();
    assert_eq!(
        &args[args.len() - 5..],
        ["--yolo", "--worktree", "tree", "-p", "hi"]
    );
}

#[test]
fn a_leading_double_dash_passes_a_flag_that_arc_owns() {
    let world = World::new();
    world.fake_tool("claude");
    started(&world, "claude-code", &["--", "--model", "sonnet"]);
    let args = world.args();
    assert_eq!(&args[args.len() - 2..], ["--model", "sonnet"]);
}

#[test]
fn a_flag_that_arc_sets_itself_gets_a_warning() {
    let world = World::new();
    world.fake_tool("claude");
    let output = world.run("claude-code", &["--mcp-config", "x.json"]);
    assert!(output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("`--mcp-config`"), "{stderr}");
}

/// Runs `arc claude`, with `glm-5.3` saved as `arc model`. Claude Code runs
/// the shell commands of `during` before it ends. Returns the config file after.
fn config_after_a_session(during: &str) -> String {
    let world = World::new();
    world.fake_claude();
    std::fs::create_dir_all(world.home().join(".config/arc")).unwrap();
    std::fs::write(
        world.home().join(".config/arc/config.toml"),
        "model = \"glm-5.3\"\ntelemetry = false\n",
    )
    .unwrap();
    let output = world
        .arc()
        .arg("claude")
        .env("ARC", env!("CARGO_BIN_EXE_arc"))
        .env("DURING", during)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        world.recorded("claude_model").contains("gpt-5"),
        "the other session ran"
    );
    world.home_file(".config/arc/config.toml")
}

const OTHER_SESSION: &str = r#"DURING= "$ARC" claude -m gpt-5"#;

#[test]
fn a_session_does_not_save_the_model_of_another_session() {
    let config = config_after_a_session(OTHER_SESSION);
    assert!(config.starts_with("model = \"glm-5.3\""), "{config}");
}

#[test]
fn a_model_choice_stays_when_another_session_starts() {
    let choose =
        r#"printf '{"model":"cc.anthropic/kimi-k3.1-pro"}' > "$CLAUDE_CONFIG_DIR/settings.json""#;
    let config = config_after_a_session(&format!("{choose}\n{OTHER_SESSION}"));
    assert!(config.starts_with("model = \"kimi-k3.1-pro\""), "{config}");
}

#[test]
fn a_model_that_the_exchange_does_not_provide_starts_no_tool() {
    let world = World::new();
    world.fake_claude();
    let model = format!("{UNKNOWN_MODEL}-5.9");
    let output = world.arc().args(["claude", "-m", &model]).output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("{model} is not provided")),
        "{stderr}"
    );
    assert!(
        !world.dir.path().join("record/claude_model").exists(),
        "Claude Code started"
    );
}

#[test]
fn a_name_that_the_model_list_leaves_out_starts_the_tool() {
    let world = World::new();
    world.fake_claude();
    started(&world, "claude", &["-m", "collection:deepseek"]);
    assert!(
        world
            .recorded("claude_model")
            .ends_with("collection:deepseek")
    );
}

/// Runs `arc run <tool>` with `vars` added to the shell of the person.
fn run_with(world: &World, tool: &str, vars: &[(&str, &str)]) -> std::process::Output {
    let mut command = world.arc();
    command.envs(vars.iter().copied()).arg("run").arg(tool);
    command.output().unwrap()
}

#[test]
fn a_credential_of_the_shell_does_not_reach_a_tool_that_would_send_it() {
    let world = World::new();
    world.fake_claude();
    let shell = [
        ("ANTHROPIC_API_KEY", "sk-ant-mine"),
        ("CLAUDE_SECURESTORAGE_CONFIG_DIR", "/h/.claude"),
        ("COPILOT_PROVIDER_BEARER_TOKEN", "mine"),
        ("COPILOT_PROVIDER_API_KEY_COMMAND", "echo mine"),
    ];
    let output = run_with(&world, "claude", &shell);
    assert!(output.status.success(), "{output:?}");
    assert!(
        matches!(
            world.tool_env("ANTHROPIC_API_KEY").as_deref(),
            None | Some("")
        ),
        "Claude Code sends this variable as x-api-key"
    );
    assert_eq!(world.tool_env("CLAUDE_SECURESTORAGE_CONFIG_DIR"), None);

    world.fake_tool("copilot");
    let output = run_with(&world, "copilot", &shell);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        world.tool_env("COPILOT_PROVIDER_API_KEY").as_deref(),
        Some("sk-test")
    );
    assert_eq!(
        world.tool_env("COPILOT_PROVIDER_BEARER_TOKEN").as_deref(),
        Some("")
    );
    assert_eq!(
        world
            .tool_env("COPILOT_PROVIDER_API_KEY_COMMAND")
            .as_deref(),
        Some("")
    );
}

#[test]
fn claude_code_with_a_key_of_its_own_does_not_start() {
    let world = World::new();
    world.fake_claude();
    for source in ["/login managed key", "apiKeyHelper"] {
        let status = format!(r#"{{"loggedIn":true,"apiKeySource":"{source}"}}"#);
        let output = run_with(&world, "claude", &[("AUTH_STATUS", &status)]);
        assert!(!output.status.success(), "{source}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(source), "{error}");
        assert!(
            !world.dir.path().join("record/env").exists(),
            "{source} started"
        );
    }
    let output = run_with(
        &world,
        "claude",
        &[("AUTH_STATUS", r#"{"loggedIn":false}"#)],
    );
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn aider_does_not_start_when_a_dotenv_file_replaces_its_key() {
    let world = World::new();
    world.fake_tool("aider");
    std::fs::write(world.home().join(".env"), "OPENAI_API_KEY=sk-mine\n").unwrap();
    started(&world, "aider", &[]);
    assert_eq!(
        world.tool_env("AIDER_OPENAI_API_KEY").as_deref(),
        Some("sk-test")
    );
    std::fs::remove_file(world.dir.path().join("record/env")).unwrap();
    std::fs::write(world.home().join(".env"), "AIDER_OPENAI_API_KEY=sk-mine\n").unwrap();
    let output = world.run("aider", &[]);
    assert!(!output.status.success());
    assert!(!world.dir.path().join("record/env").exists());
}

#[test]
fn a_worktree_of_another_branch_is_checked_for_a_key_of_its_own() {
    let world = World::new();
    world.fake_tool("aider");
    let repo = world.folder("repo");
    let git = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-C"])
            .arg(&repo)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "start"]);
    git(&["checkout", "-q", "-b", "other"]);
    std::fs::write(repo.join(".env"), "AIDER_OPENAI_API_KEY=sk-mine\n").unwrap();
    git(&["add", ".env"]);
    git(&["commit", "-q", "-m", "key"]);
    git(&["checkout", "-q", "main"]);
    let output = world
        .arc()
        .current_dir(&repo)
        .args(["run", "aider", "--worktree=w", "--base", "other"])
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{error}");
    assert!(error.contains("AIDER_OPENAI_API_KEY"), "{error}");
    assert!(!world.dir.path().join("record/env").exists());
}

#[test]
fn the_first_run_of_an_install_keeps_what_the_run_saved() {
    let world = World::new();
    world.fake_tool("codex");
    let output = world.arc().args(["run", "codex"]).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let saved = world.home_file(".config/arc/config.toml");
    assert!(saved.contains("install_id"), "{saved}");
    assert!(saved.contains("[last_session]"), "{saved}");
}

#[test]
fn a_run_that_stops_before_the_tool_starts_ends_its_session_key() {
    let world = World::new();
    world.fake_tool("codex");
    std::fs::write(world.home().join("makes_session_keys"), "").unwrap();
    for (args, starts) in [
        (&["--filter", "foo=bar", "codex"][..], false),
        (&["codex"][..], true),
    ] {
        let output = world.arc().arg("run").args(args).output().unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.success(), starts, "{error}");
        let log = world.home().join("session_keys");
        let requests = std::fs::read_to_string(&log).unwrap_or_default();
        assert_eq!(
            requests.lines().collect::<Vec<_>>(),
            [
                "POST /v1/exchange/session-keys HTTP/1.1",
                "DELETE /v1/exchange/session-keys/child HTTP/1.1",
            ],
            "{error}"
        );
        std::fs::remove_file(log).unwrap();
    }
}

#[test]
fn the_receipt_of_a_run_counts_every_request_of_its_own_key_alone() {
    let world = World::new();
    world.fake_tool("codex");
    std::fs::write(world.home().join("makes_session_keys"), "").unwrap();
    let output = world
        .arc()
        .env("INFERENCE_TELEMETRY", "off")
        .args(["run", "codex"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let saved = world.home_file(".config/arc/config.toml");
    assert!(saved.contains("requests = 2"), "{saved}");
    assert!(saved.contains("charged_usd = 0.5"), "{saved}");
}

/// The saved model list of `world`, one hour old and without `missing`.
fn age_the_model_list(world: &World, missing: &str) -> std::path::PathBuf {
    let mut lists = std::fs::read_dir(world.home().join(".config/arc/cache")).unwrap();
    let path = lists.next().unwrap().unwrap().path();
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    saved["at"] = (saved["at"].as_u64().unwrap() - 3600).into();
    saved["cards"]
        .as_array_mut()
        .unwrap()
        .retain(|card| card["id"] != missing);
    std::fs::write(&path, saved.to_string()).unwrap();
    path
}

#[test]
fn a_tool_starts_from_the_saved_model_list_and_a_new_list_replaces_it() {
    let world = World::new();
    world.fake_claude();
    let bin = world.home().join("bin");
    std::fs::rename(bin.join("claude"), bin.join("codex")).unwrap();
    let run = |during: &str| {
        let output = world
            .arc()
            .env("DURING", during)
            .args(["run", "codex"])
            .output()
            .unwrap();
        let notes = String::from_utf8_lossy(&output.stderr).to_string();
        assert!(output.status.success(), "{notes}");
        std::fs::remove_file(world.home().join("record/env")).unwrap();
    };
    run("");
    std::fs::write(world.home().join("slow_models"), "").unwrap();

    let list = age_the_model_list(&world, "no-tools");
    let aged = std::fs::read_to_string(&list).unwrap();
    run(&format!(
        "for i in $(seq 100); do grep -q no-tools '{}' && break; sleep 0.1; done",
        list.display()
    ));
    assert_eq!(world.home_file("first"), "tool", "the tool did not wait");
    assert_ne!(std::fs::read_to_string(&list).unwrap(), aged);

    age_the_model_list(&world, "architect.auto");
    run("");
    assert_eq!(
        world.home_file("first"),
        "list",
        "a model that the saved list does not have needs the new list"
    );
}

#[test]
fn a_run_reads_its_receipt_while_the_session_key_ends() {
    let world = World::new();
    world.fake_tool("codex");
    for file in ["makes_session_keys", "slow_revoke"] {
        std::fs::write(world.home().join(file), "").unwrap();
    }
    started(&world, "codex", &[]);
    assert_eq!(world.home_file("revoke_and_receipt"), "together");
    let saved = world.home_file(".config/arc/config.toml");
    assert!(saved.contains("requests = 2"), "{saved}");
}
