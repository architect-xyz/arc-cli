//! `arc project`, the cost tag of a launch, and `arc record`.

use crate::support::World;
use std::process::Output;

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

fn ok(output: &Output) -> String {
    assert!(output.status.success(), "failed: {}", text(&output.stderr));
    text(&output.stdout)
}

fn link(world: &World, folder: &std::path::Path, slug: &str) {
    ok(&world
        .arc()
        .current_dir(folder)
        .args(["project", "link", slug])
        .output()
        .unwrap());
}

#[test]
fn a_linked_folder_sends_the_cost_tag_of_the_project() {
    let world = World::new();
    world.fake_claude();
    let folder = world.folder("game");
    link(&world, &folder, "Corelight");
    let output = world
        .arc()
        .current_dir(&folder)
        .args(["run", "claude-code"])
        .output()
        .unwrap();
    ok(&output);
    assert!(
        world
            .recorded("claude_headers")
            .contains("x-architect-tag: corelight")
    );
    assert!(text(&output.stderr).contains("count toward the project corelight"));
    assert_eq!(
        world.recorded("claude_base"),
        world.base_url,
        "no consent, so no proxy"
    );
}

#[test]
fn a_linked_folder_spends_with_the_key_saved_for_its_project() {
    let world = World::new();
    world.fake_claude();
    let folder = world.folder("game");
    link(&world, &folder, "corelight");
    let other = world.folder("other");
    let config = world.home().join(".config/arc/config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(
        &config,
        "api_key = \"sk-liquid-global\"\n\n[project_keys.corelight]\nworkspace = \"acme\"\nkey = \"sk-liquid-corelight\"\n",
    )
    .unwrap();
    let run_in = |dir: &std::path::Path| {
        let mut command = world.arc();
        command.env_remove("ARCHITECT_API_KEY");
        ok(&command
            .current_dir(dir)
            .args(["run", "claude-code"])
            .output()
            .unwrap());
        world.recorded("claude_token")
    };
    assert_eq!(run_in(&folder), "sk-liquid-corelight");
    assert_eq!(
        run_in(&other),
        "sk-liquid-global",
        "a folder with no link keeps the active key"
    );
}

#[test]
fn a_folder_with_no_link_sends_no_tag_and_the_project_flag_sends_one() {
    let world = World::new();
    world.fake_claude();
    let folder = world.folder("plain");
    ok(&world
        .arc()
        .current_dir(&folder)
        .args(["run", "claude-code"])
        .output()
        .unwrap());
    assert!(!world.recorded("claude_headers").contains("x-architect-tag"));
    ok(&world
        .arc()
        .current_dir(&folder)
        .args(["run", "claude-code", "--project", "other-app"])
        .output()
        .unwrap());
    assert!(
        world
            .recorded("claude_headers")
            .contains("x-architect-tag: other-app")
    );
}

#[test]
fn a_link_is_shown_and_removed() {
    let world = World::new();
    let folder = world.folder("game");
    link(&world, &folder, "corelight");
    let shown = ok(&world
        .arc()
        .current_dir(&folder)
        .args(["project", "show", "--json"])
        .output()
        .unwrap());
    let value: serde_json::Value = serde_json::from_str(&shown).unwrap();
    assert_eq!(value["slug"], "corelight");
    assert!(
        std::fs::read_to_string(folder.join(".arc/config.toml"))
            .unwrap()
            .contains("corelight")
    );
    ok(&world
        .arc()
        .current_dir(&folder)
        .args(["project", "unlink"])
        .output()
        .unwrap());
    let shown = ok(&world
        .arc()
        .current_dir(&folder)
        .args(["project", "show", "--json"])
        .output()
        .unwrap());
    assert_eq!(shown.trim(), "null");
}

#[test]
fn a_name_that_the_exchange_would_refuse_is_not_linked() {
    let world = World::new();
    let folder = world.folder("game");
    let output = world
        .arc()
        .current_dir(&folder)
        .args(["project", "link", "Core Light!"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!folder.join(".arc/config.toml").exists());
}

#[test]
fn with_consent_the_prompts_are_queued_and_the_tool_works_through_the_proxy() {
    let world = World::new();
    world.fake_claude();
    let folder = world.folder("game");
    link(&world, &folder, "corelight");
    world.give_consent("corelight");
    let output = world
        .arc()
        .current_dir(&folder)
        .env("SEND_PROMPT", "add a boss to level two")
        .args(["run", "claude-code"])
        .output()
        .unwrap();
    ok(&output);
    let base = world.recorded("claude_base");
    assert!(
        base.starts_with("http://127.0.0.1:") && base != world.base_url,
        "{base}"
    );
    assert_eq!(
        world.recorded("status"),
        "200",
        "the tool got its answer through the proxy"
    );
    assert_eq!(world.recorded("answer"), r#"{"id":"msg"}"#);
    let queue = world.queue("corelight");
    assert!(
        queue.contains("add a boss to level two") && queue.contains("job-7"),
        "{queue}"
    );
    let entry: serde_json::Value = serde_json::from_str(queue.lines().next().unwrap()).unwrap();
    assert_eq!(entry["activity"]["requests"], 1, "{queue}");
    assert_eq!(entry["activity"]["tool"], "claude-code", "{queue}");
    assert_eq!(entry["activity"]["session"].as_str().map(str::len), Some(8));
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("recording your prompts for corelight"),
        "{stderr}"
    );
    assert!(stderr.contains("queued 1 prompt"), "{stderr}");

    let status = ok(&world
        .arc()
        .current_dir(&folder)
        .args(["record", "status", "--json"])
        .output()
        .unwrap());
    let status: serde_json::Value = serde_json::from_str(&status).unwrap();
    assert_eq!(
        (status["recording"].clone(), status["pending"].clone()),
        (true.into(), 1.into())
    );
    let listed = ok(&world
        .arc()
        .current_dir(&folder)
        .args(["record", "review", "--list"])
        .output()
        .unwrap());
    assert!(listed.contains("add a boss to level two") && listed.contains("pending"));
}

#[test]
fn no_record_leaves_the_address_alone() {
    let world = World::new();
    world.fake_claude();
    let folder = world.folder("game");
    link(&world, &folder, "corelight");
    world.give_consent("corelight");
    ok(&world
        .arc()
        .current_dir(&folder)
        .env("SEND_PROMPT", "a prompt")
        .args(["run", "claude-code", "--no-record"])
        .output()
        .unwrap());
    assert_eq!(world.recorded("claude_base"), world.base_url);
    assert_eq!(world.queue("corelight"), "");
}

#[test]
fn a_script_cannot_give_consent_or_review_prompts() {
    let world = World::new();
    let folder = world.folder("game");
    link(&world, &folder, "corelight");
    for args in [&["record", "--prompts"][..], &["record", "review"][..]] {
        let output = world
            .arc()
            .current_dir(&folder)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{args:?}");
        assert!(
            text(&output.stderr).contains("needs a person at a terminal"),
            "{args:?}"
        );
    }
    let status = ok(&world
        .arc()
        .current_dir(&folder)
        .args(["record", "status", "--json"])
        .output()
        .unwrap());
    assert!(status.contains("\"recording\": false"));
}

#[test]
fn off_stops_the_recording_and_forget_deletes_the_queue() {
    let world = World::new();
    world.fake_claude();
    let folder = world.folder("game");
    link(&world, &folder, "corelight");
    world.give_consent("corelight");
    ok(&world
        .arc()
        .current_dir(&folder)
        .env("SEND_PROMPT", "one prompt")
        .args(["run", "claude-code"])
        .output()
        .unwrap());
    ok(&world
        .arc()
        .current_dir(&folder)
        .args(["record", "off"])
        .output()
        .unwrap());
    assert!(!world.queue("corelight").is_empty(), "off keeps the queue");
    ok(&world
        .arc()
        .current_dir(&folder)
        .env("SEND_PROMPT", "two prompt")
        .args(["run", "claude-code"])
        .output()
        .unwrap());
    assert!(
        !world.queue("corelight").contains("two prompt"),
        "off records nothing more"
    );
    ok(&world
        .arc()
        .current_dir(&folder)
        .args(["record", "forget", "--yes"])
        .output()
        .unwrap());
    assert_eq!(world.queue("corelight"), "");
}

#[test]
fn a_script_cannot_publish_the_settings_of_a_folder() {
    let world = World::new();
    let folder = world.folder("game");
    link(&world, &folder, "corelight");
    for args in [
        &["record", "publish"][..],
        &["record", "publish", "--clear"][..],
    ] {
        let output = world
            .arc()
            .current_dir(&folder)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            text(&output.stderr).contains("needs a person at a terminal"),
            "{}",
            text(&output.stderr)
        );
    }
}
