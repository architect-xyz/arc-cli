//! `arc enable`, the start of an add-on, and `arc update` for add-ons.

use crate::support::World;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const TARGET: &str = env!("INFERENCE_TARGET");

/// A folder of release files. The fake exchange serves it at `/cli`.
struct Site<'a>(&'a World);

impl Site<'_> {
    fn dir(&self) -> PathBuf {
        self.0.folder("site/cli")
    }

    fn write(&self, path: &str, bytes: &[u8]) {
        let path = self.dir().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// Releases a version of `provider` that records what it gets.
    fn release(&self, version: &str, protocol: u32) -> String {
        let script = format!(
            "#!/bin/sh\necho 'provider {version}'\nfor a in \"$@\"; do echo \"$a\"; done > \"$RECORD/args\"\nenv > \"$RECORD/env\"\nexit 7\n"
        );
        let archive = archive("arc-provider", script.as_bytes());
        let path = format!("addons/provider/v{version}/arc-provider.tar.gz");
        self.write(&path, &archive);
        let sha256 = hex::encode(Sha256::digest(&archive));
        self.manifest(version, protocol, &path, &sha256);
        path
    }

    fn manifest(&self, version: &str, protocol: u32, path: &str, sha256: &str) {
        let manifest = serde_json::json!({
            "version": version,
            "protocol": protocol,
            "assets": { TARGET: { "path": path, "sha256": sha256 } },
        });
        self.write(
            "addons/provider/latest.json",
            manifest.to_string().as_bytes(),
        );
    }
}

fn archive(name: &str, contents: &[u8]) -> Vec<u8> {
    let gz = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    let mut tar = tar::Builder::new(gz);
    let mut header = tar::Header::new_gnu();
    header.set_size(contents.len() as u64);
    header.set_mode(0o755);
    header.set_cksum();
    tar.append_data(&mut header, name, contents).unwrap();
    tar.into_inner().unwrap().finish().unwrap()
}

fn command(world: &World, args: &[&str]) -> Command {
    let mut command = world.arc();
    command
        .env("INFERENCE_CLI_URL", format!("{}/cli", world.base_url))
        .stdin(Stdio::null())
        .args(args);
    command
}

fn arc(world: &World, args: &[&str]) -> Output {
    command(world, args).output().unwrap()
}

fn ok(world: &World, args: &[&str]) -> String {
    let output = arc(world, args);
    assert!(output.status.success(), "{args:?}: {}", stderr(&output));
    String::from_utf8(output.stdout).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn refused(world: &World, args: &[&str], message: &str) {
    let output = arc(world, args);
    assert_eq!(output.status.code(), Some(1), "{args:?}");
    assert!(stderr(&output).contains(message), "{}", stderr(&output));
}

fn installed(world: &World) -> PathBuf {
    world.home().join(".local/share/arc/addons/provider")
}

/// Saves a sign-in of `arc login --provider`, as `arc` writes it.
fn sign_in_as_provider(world: &World) {
    let dir = world.home().join(".config/arc");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("config.toml"),
        "account_url = \"https://gateway.test\"\n\n[provider_session]\nworkspace = \"seller\"\n\
         token = \"lqc_seller\"\nscopes = [\"provider\", \"provider_manage\"]\n",
    )
    .unwrap();
}

#[test]
fn an_enabled_add_on_gets_its_arguments_unchanged_and_the_provider_sign_in() {
    let world = World::new();
    sign_in_as_provider(&world);
    Site(&world).release("0.1.0", 2);
    ok(&world, &["enable", "provider"]);
    assert!(ok(&world, &["enable"]).contains("0.1.0"));

    let typed = ["provider", "--workspace", "x", "--model=y", "--", "-h"];
    let output = arc(&world, &typed);
    assert_eq!(output.status.code(), Some(7), "{}", stderr(&output));
    assert_eq!(output.stdout, b"provider 0.1.0\n");
    assert_eq!(world.args(), typed[1..]);
    for (name, value) in [
        ("INFERENCE_PROVIDER_TOKEN", "lqc_seller"),
        ("INFERENCE_WORKSPACE", "seller"),
        ("INFERENCE_ACCOUNT_URL", "https://gateway.test"),
        ("ARCHITECT_BASE_URL", &world.base_url),
        ("INFERENCE_ADDON_PROTOCOL", "2"),
    ] {
        assert_eq!(world.tool_env(name).as_deref(), Some(value), "{name}");
    }
}

#[test]
fn an_add_on_never_gets_the_api_key_and_starts_before_a_provider_sign_in() {
    let world = World::new();
    Site(&world).release("0.1.0", 2);
    ok(&world, &["enable", "provider"]);
    let status = command(&world, &["provider", "list"])
        .env("INFERENCE_PROVIDER_TOKEN", "lqc_of_the_shell")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(7));
    assert_eq!(world.tool_env("ARCHITECT_API_KEY"), None);
    assert_eq!(world.tool_env("INFERENCE_PROVIDER_TOKEN"), None);
}

#[test]
fn an_add_on_that_is_not_enabled_does_not_run_from_the_path() {
    let world = World::new();
    world.fake_tool("arc-provider");
    refused(&world, &["provider"], "run `arc enable provider`");
    assert!(!Path::new(&world.home().join("record/args")).exists());

    Site(&world).release("0.1.0", 2);
    ok(&world, &["enable", "provider"]);
    let record = installed(&world).join("installed.json");
    std::fs::write(record, r#"{"version":"0.1.0","protocol":0}"#).unwrap();
    refused(&world, &["provider"], "does not work with this arc");

    ok(&world, &["disable", "provider"]);
    assert!(!installed(&world).exists());
    refused(&world, &["provider"], "run `arc enable provider`");
    assert!(ok(&world, &["disable", "provider"]).contains("not enabled"));
}

#[test]
fn a_download_that_is_not_right_installs_nothing() {
    let world = World::new();
    let site = Site(&world);
    refused(&world, &["enable", "provider"], "has no release yet");
    site.write("addons/provider/latest.json", b"<!doctype html>");
    refused(&world, &["enable", "provider"], "has no release yet");

    let path = site.release("0.1.0", 3);
    refused(&world, &["enable", "provider"], "needs a newer arc");
    site.manifest("0.1.0", 1, &path, "");
    refused(&world, &["enable", "provider"], "no release for this arc");
    site.manifest("0.1.0", 2, &path, &"0".repeat(64));
    refused(&world, &["enable", "provider"], "checksum");
    site.manifest("../../x", 2, &path, &"0".repeat(64));
    refused(&world, &["enable", "provider"], "is not a version");
    assert!(!installed(&world).exists());
}

#[test]
fn update_replaces_an_enabled_add_on_and_adds_no_other() {
    let world = World::new();
    let site = Site(&world);
    site.write("latest.json", br#"{"version":"0.0.1","assets":{}}"#);
    site.release("0.1.0", 2);
    ok(&world, &["update"]);
    assert!(!installed(&world).exists());

    ok(&world, &["enable", "provider"]);
    site.release("0.2.0", 2);
    ok(&world, &["update"]);
    assert_eq!(arc(&world, &["provider"]).stdout, b"provider 0.2.0\n");

    site.release("0.3.0", 3);
    refused(&world, &["update"], "cannot update provider");
    assert_eq!(arc(&world, &["provider"]).stdout, b"provider 0.2.0\n");
}

#[test]
fn a_new_arc_updates_the_add_ons() {
    a_new_arc_installs(false);
}

#[test]
fn an_update_takes_the_archive_that_holds_only_arc() {
    a_new_arc_installs(true);
}

fn a_new_arc_installs(small: bool) {
    let world = World::new();
    let site = Site(&world);
    site.release("0.1.0", 2);
    ok(&world, &["enable", "provider"]);

    let new = archive(
        "arc",
        b"#!/bin/sh\nfor a in \"$@\"; do echo \"$a\"; done > \"$RECORD/args\"\n",
    );
    site.write("arc.tar.gz", &new);
    let asset = serde_json::json!({ TARGET: {
        "path": "arc.tar.gz",
        "sha256": hex::encode(Sha256::digest(&new)),
    }});
    let both = serde_json::json!({ TARGET: { "path": "both.tar.gz", "sha256": "" } });
    let manifest = match small {
        true => serde_json::json!({ "version": "999.0.0", "assets": both, "arc_assets": asset }),
        false => serde_json::json!({ "version": "999.0.0", "assets": asset }),
    };
    site.write("latest.json", manifest.to_string().as_bytes());

    // `arc update` replaces its own file, so it runs from a copy. `cp` makes the
    // copy, because Linux does not start a file that a process has open to write,
    // and a process that another test starts can hold an open file of this one.
    let copy = world.home().join("arc-copy");
    let made = Command::new("cp")
        .args([Path::new(env!("CARGO_BIN_EXE_arc")), &copy])
        .status()
        .unwrap();
    assert!(made.success());
    let output = Command::new(&copy)
        .arg("update")
        .current_dir(world.home())
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("ARCHITECT_BASE_URL", &world.base_url)
        .env("HOME", world.home())
        .env("RECORD", world.home().join("record"))
        .env("INFERENCE_CLI_URL", format!("{}/cli", world.base_url))
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(world.args(), ["update", "--addons-only"]);
}
