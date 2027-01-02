//! Which model `arc claude` starts with, and that no other tool reads the
//! settings of Claude Code.

use crate::support::World;
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;

const SESSION: &str = "09edd378-5c44-47b5-bf03-97c89a22cc66";

/// A program that records its arguments and its environment.
fn fake(world: &World, program: &str) {
    let path = world.dir.path().join("bin").join(program);
    std::fs::write(
        &path,
        "#!/bin/sh\n\
         if [ \"$1\" = --version ]; then echo \"v1.0.0\"; exit 0; fi\n\
         printf '%s\\n' \"$@\" > \"$RECORD/args\"\n\
         env > \"$RECORD/env\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

struct Started {
    args: Vec<String>,
    env: BTreeMap<String, String>,
}

impl Started {
    fn model(&self) -> Option<&str> {
        self.env.get("ANTHROPIC_MODEL").map(String::as_str)
    }
}

/// What the tool got, with the folder and the address of the world replaced,
/// so that two worlds compare.
fn start(world: &World, args: &[&str], env: &[(&str, &str)]) -> Started {
    let output = world
        .arc()
        .args(args)
        .envs(env.iter().copied())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let same = |text: String| {
        let real = world.home().canonicalize().unwrap();
        text.replace(&real.display().to_string(), "HOME")
            .replace(&world.home().display().to_string(), "HOME")
            .replace(&world.base_url, "EXCHANGE")
    };
    Started {
        args: same(world.recorded("args"))
            .lines()
            .map(str::to_string)
            .collect(),
        env: same(world.recorded("env"))
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
    }
}

fn write(world: &World, name: &str, text: &str) {
    let path = world.home().join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn claude() -> World {
    let world = World::new();
    fake(&world, "claude");
    world
}

fn flag(started: &Started) -> Option<&str> {
    let at = started.args.iter().position(|arg| arg == "--model")?;
    Some(&started.args[at + 1])
}

#[test]
fn the_model_is_a_flag_that_no_setting_of_a_plain_claude_replaces() {
    let world = claude();
    let plain = r#"{"model":"gpt-5","env":{"ANTHROPIC_MODEL":"gpt-5"}}"#;
    for name in [".claude/settings.json", ".claude/settings.local.json"] {
        write(&world, name, plain);
    }
    let shell = [("ANTHROPIC_MODEL", "gpt-5")];
    for (args, model) in [
        (&["claude"][..], "cc.anthropic/claude-opus-5-5"),
        (
            &["claude", "-m", "architect.auto"],
            "cc.anthropic/architect.auto",
        ),
        (
            &["claude", "--settings", r#"{"model":"glm"}"#],
            "cc.anthropic/glm-5.3",
        ),
    ] {
        let started = start(&world, args, &shell);
        assert_eq!(flag(&started), Some(model), "{args:?}");
        assert_eq!(started.model(), Some(model), "{args:?}");
    }
    for name in [".claude/settings.json", ".claude/settings.local.json"] {
        assert_eq!(world.home_file(name), plain, "arc does not write it");
    }
}

#[test]
fn claude_code_restores_the_model_of_a_session() {
    let world = claude();
    for resume in [&["--resume", SESSION][..], &["--continue"], &["-r"]] {
        let args = [&["claude"], resume].concat();
        let started = start(&world, &args, &[("ANTHROPIC_MODEL", "gpt-5")]);
        assert_eq!(
            (started.model(), flag(&started)),
            (None, None),
            "{resume:?}"
        );
    }
    let named = start(&world, &["claude", "-m", "gpt-5", "-r", SESSION], &[]);
    assert_eq!(flag(&named), Some("cc.anthropic/gpt-5"));
}

#[test]
fn a_model_flag_for_claude_code_is_the_only_one() {
    let world = claude();
    let started = start(&world, &["claude", "--", "--model", "sonnet"], &[]);
    let flags = started.args.iter().filter(|arg| *arg == "--model").count();
    assert_eq!((flags, flag(&started)), (1, Some("sonnet")));
}

#[test]
fn no_other_tool_reads_the_model_settings_of_claude_code() {
    for (tool, program) in [
        ("codex", "codex"),
        ("copilot-cli", "copilot"),
        ("deepseek-harness", "dsh"),
        ("grok-build", "grok"),
        ("pi", "pi"),
        ("omp", "omp"),
        ("opencode", "opencode"),
        ("cline", "cline"),
        ("goose", "goose"),
        ("crush", "crush"),
        ("factory-droid", "droid"),
        ("freehand", "freehand"),
        ("qwen-code", "qwen"),
        ("mistral-vibe", "vibe"),
        ("kilo", "kilo"),
        ("kimi-cli", "kimi"),
        ("aider", "aider"),
        ("open-interpreter", "interpreter"),
        ("nanobot", "nanobot"),
        ("codewhale", "codewhale"),
        ("deepagents", "dcode"),
        ("openhands-cli", "openhands"),
        ("hermes-agent", "hermes"),
        ("openclaw", "openclaw"),
    ] {
        let clean = World::new();
        fake(&clean, program);
        let set = World::new();
        fake(&set, program);
        for name in [".claude/settings.json", ".claude/settings.local.json"] {
            write(
                &set,
                name,
                r#"{"model":"gpt-5","env":{"ANTHROPIC_MODEL":"gpt-5"}}"#,
            );
        }
        let expected = start(&clean, &["run", tool, "--resume"], &[]);
        let mut got = start(
            &set,
            &["run", tool, "--resume"],
            &[("ANTHROPIC_MODEL", "gpt-5")],
        );
        assert_eq!(got.args, expected.args, "{tool}");
        assert_eq!(
            got.env.remove("ANTHROPIC_MODEL").as_deref(),
            Some("gpt-5"),
            "{tool} passes it on"
        );
        assert_eq!(got.env, expected.env, "{tool}");
    }
}

#[test]
fn a_run_without_a_terminal_gets_no_header() {
    let world = claude();
    let started = start(&world, &["claude", "-p", "hi"], &[]);
    for name in ["CLAUDE_CODE_PLUGIN_DIRS", "INFERENCE_CLAUDE_SUBAGENT"] {
        assert_eq!(started.env.get(name), None, "{name}");
    }
    assert!(!world.home().join(".config/arc/claude/arc-header").exists());
}
