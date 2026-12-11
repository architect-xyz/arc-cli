//! `arc update`, and the line that says a newer version exists.

use crate::config::{Config, UpdateCheck};
use crate::ui::Spinner;
use anyhow::{Context, Result, bail};
use console::style;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{IsTerminal, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::task::JoinHandle;

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const TARGET: &str = env!("INFERENCE_TARGET");
const DAY: u64 = 24 * 3600;

#[derive(Deserialize)]
struct Release {
    version: String,
    assets: BTreeMap<String, Asset>,
    /// The CLI's changes in each release, by version.
    #[serde(default)]
    changes: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct Asset {
    path: String,
    sha256: String,
}

/// The installer reads the same variable.
fn releases_url() -> String {
    std::env::var("INFERENCE_CLI_URL").map_or_else(
        |_| "https://inference.ai.exchange/cli".into(),
        |url| url.trim_end_matches('/').into(),
    )
}

/// A package manager that owns the binary. `arc update` must not replace a
/// file that the manager tracks, because the manager then reports the old
/// version and may undo the change.
#[derive(Debug, PartialEq)]
enum Manager {
    Homebrew,
    Cargo,
}

impl Manager {
    /// `exe` is the path with links resolved, so a Homebrew link in `bin`
    /// shows its folder in the Cellar.
    fn of(exe: &Path, cargo_home: Option<&Path>) -> Option<Self> {
        if exe.components().any(|c| c.as_os_str() == "Cellar") {
            return Some(Self::Homebrew);
        }
        let cargo_bin = cargo_home?.join("bin");
        exe.starts_with(cargo_bin).then_some(Self::Cargo)
    }

    fn detect(exe: &Path) -> Option<Self> {
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let cargo_home = std::env::var_os("CARGO_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| home.map(|h| h.join(".cargo")))
            .and_then(|p| fs::canonicalize(p).ok());
        Self::of(exe, cargo_home.as_deref())
    }

    fn command(&self) -> &'static str {
        match self {
            Self::Homebrew => "brew upgrade architect-xyz/tap/arc",
            Self::Cargo => "cargo install architect-arc --locked",
        }
    }
}

fn parse(version: &str) -> Result<Version> {
    let version = version.trim();
    Version::parse(version.strip_prefix('v').unwrap_or(version))
        .with_context(|| format!("{version:?} is not a version"))
}

fn http(timeout: Duration) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent(concat!("arc-cli/", env!("CARGO_PKG_VERSION")))
        .timeout(timeout)
        .build()?)
}

async fn get(http: &reqwest::Client, url: &str) -> Result<reqwest::Response> {
    http.get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .with_context(|| format!("cannot download {url}"))
}

pub async fn run() -> Result<()> {
    let origin = releases_url();
    let http = http(Duration::from_secs(300))?;
    println!();
    let spinner = Spinner::start("checking for a new version");
    let release: Release = get(&http, &format!("{origin}/latest.json"))
        .await?
        .json()
        .await?;
    drop(spinner);
    let (current, latest) = (parse(CURRENT)?, parse(&release.version)?);
    let exe = std::env::current_exe()
        .and_then(fs::canonicalize)
        .context("cannot find the path of arc")?;
    let manager = Manager::detect(&exe);
    if latest <= current {
        println!(
            "  {} arc {} is up to date\n",
            style("✓").green().bold(),
            style(&current).bold()
        );
        return Ok(());
    }
    if let Some(manager) = manager {
        bail!(
            "arc {latest} is available, but {} installed this copy. Run this command instead:\n  {}",
            match manager {
                Manager::Homebrew => "Homebrew",
                Manager::Cargo => "cargo",
            },
            manager.command()
        );
    }
    let asset = release.assets.get(TARGET).with_context(|| {
        format!(
            "arc has no build for {TARGET}. See {origin}/install.sh for the systems it supports."
        )
    })?;
    let spinner = Spinner::start(format!("downloading arc {latest}"));
    let archive = get(&http, &format!("{origin}/{}", asset.path))
        .await?
        .bytes()
        .await?;
    spinner.finish(format!(
        "downloaded arc {latest} {}",
        style(format!("· {:.1} MB · {TARGET}", archive.len() as f64 / 1e6)).dim()
    ));
    verify(&archive, &asset.sha256)?;
    eprintln!("  {} checksum verified", style("✓").green());
    replace(&exe, &unpack(&archive)?, &origin)?;
    eprintln!(
        "  {} installed {}",
        style("✓").green(),
        style(exe.display()).dim()
    );
    println!(
        "\n  {} {} {} {}\n",
        style("arc").bold(),
        style(&current).dim(),
        style("→").dim(),
        style(&latest).green().bold()
    );
    let notes = notes(&release.changes, &current, &latest);
    if !notes.is_empty() {
        println!("  {}", style("What's new").bold());
        for line in notes.iter().take(NOTES) {
            println!("  {} {line}", style("·").color256(crate::ui::BLUE));
        }
        if notes.len() > NOTES {
            println!(
                "  {}",
                style(format!("  and {} more", notes.len() - NOTES)).dim()
            );
        }
        println!();
    }
    Ok(())
}

/// The maximum number of notes that `update` shows. It counts the rest.
const NOTES: usize = 6;

/// The notes of each release after `current` up to `latest`, newest first.
fn notes(
    changes: &BTreeMap<String, Vec<String>>,
    current: &Version,
    latest: &Version,
) -> Vec<String> {
    let mut releases: Vec<(Version, &Vec<String>)> = changes
        .iter()
        .filter_map(|(version, notes)| Some((parse(version).ok()?, notes)))
        .filter(|(version, _)| version > current && version <= latest)
        .collect();
    releases.sort_by(|a, b| b.0.cmp(&a.0));
    releases
        .into_iter()
        .flat_map(|(_, notes)| notes.clone())
        .collect()
}

fn verify(archive: &[u8], sha256: &str) -> Result<()> {
    if hex::encode(Sha256::digest(archive)) != sha256 {
        bail!("the download does not match its checksum. Nothing was installed.");
    }
    Ok(())
}

fn unpack(archive: &[u8]) -> Result<Vec<u8>> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar.entries()? {
        let mut entry = entry?;
        if entry.path()?.file_name().is_some_and(|name| name == "arc") {
            let mut binary = vec![];
            entry.read_to_end(&mut binary)?;
            return Ok(binary);
        }
    }
    bail!("the download has no file named arc")
}

/// The temporary file is in the same directory as `exe` because a rename is
/// atomic only within one file system. If a step fails, the old binary stays.
fn replace(exe: &Path, binary: &[u8], origin: &str) -> Result<()> {
    let dir = exe.parent().context("the path of arc has no directory")?;
    let tmp = dir.join(format!(".arc-update-{}", std::process::id()));
    if let Err(e) = fs::write(&tmp, binary) {
        bail!(
            "cannot write to {dir}: {e}. Run this command instead:\n  \
             curl -fsSL {origin}/install.sh | sudo INFERENCE_INSTALL_DIR={dir} bash",
            dir = dir.display()
        );
    }
    let result = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))
        .and_then(|()| fs::rename(&tmp, exe))
        .with_context(|| format!("cannot replace {}", exe.display()));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Shows the newest version that the last check found. If that check is a day
/// old or more, a new check runs while the command runs, so it adds no wait to
/// most commands.
pub struct Notice {
    saved: Option<String>,
    refresh: Option<JoinHandle<Option<String>>>,
}

impl Notice {
    /// Returns `None` when the notice is off for this run.
    pub fn begin(config: &Config, command: &str) -> Option<Self> {
        let set =
            |name| std::env::var(name).is_ok_and(|v| !matches!(v.as_str(), "" | "0" | "false"));
        if !std::io::stderr().is_terminal()
            || command == "update"
            || set("CI")
            || set("INFERENCE_NO_UPDATE_CHECK")
        {
            return None;
        }
        let check = config.update_check.as_ref();
        let refresh = due(check.map(|c| c.at), unix_now()).then(|| tokio::spawn(fetch_latest()));
        Some(Self {
            saved: check.and_then(|c| c.latest.clone()),
            refresh,
        })
    }

    /// Saves the result of a new check and prints the line. Errors are ignored,
    /// so the check never changes the result of the command.
    pub async fn finish(self, config_path: &Path) {
        let mut latest = self.saved;
        if let Some(task) = self.refresh {
            // A slow check must not hold the command's exit; the next run tries again.
            let fresh = tokio::time::timeout(EXIT_WAIT, task).await;
            latest = fresh.ok().and_then(Result::ok).flatten().or(latest);
            // Load the file again, because the command can have changed it.
            if let Ok(mut config) = Config::load(config_path) {
                config.update_check = Some(UpdateCheck {
                    at: unix_now(),
                    latest: latest.clone(),
                });
                let _ = config.save(config_path);
            }
        }
        if let Some(latest) = latest.filter(|latest| newer(CURRENT, latest)) {
            let command = std::env::current_exe()
                .and_then(fs::canonicalize)
                .ok()
                .and_then(|exe| Manager::detect(&exe))
                .map_or("arc update", |m| m.command());
            eprintln!(
                "{}",
                style(format!("arc {latest} is available: run `{command}`")).yellow()
            );
        }
    }
}

fn newer(current: &str, latest: &str) -> bool {
    matches!((parse(current), parse(latest)), (Ok(c), Ok(l)) if l > c)
}

const EXIT_WAIT: Duration = Duration::from_millis(300);

fn due(last_check: Option<u64>, now: u64) -> bool {
    last_check.is_none_or(|at| at.abs_diff(now) >= DAY)
}

async fn fetch_latest() -> Option<String> {
    let http = http(Duration::from_millis(1500)).ok()?;
    let text = get(&http, &format!("{}/latest.txt", releases_url()))
        .await
        .ok()?
        .text()
        .await
        .ok()?;
    parse(&text).ok().map(|v| v.to_string())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_version_counts() {
        for (current, latest, expected) in [
            ("1.10.1", "1.10.2", true),
            ("1.10.9", "v1.10.10\n", true),
            ("1.10.2", "1.10.2", false),
            ("1.10.2", "1.10.1", false),
            ("1.10.2", "nonsense", false),
        ] {
            assert_eq!(newer(current, latest), expected, "{latest}");
        }
    }

    #[test]
    fn notes_cover_the_skipped_releases_newest_first() {
        let changes = ["1.12.0", "1.13.0", "1.14.0", "1.15.0"]
            .map(|v| (v.to_string(), vec![v.to_string()]))
            .into();
        let notes = notes(
            &changes,
            &parse("1.12.0").unwrap(),
            &parse("1.14.0").unwrap(),
        );
        assert_eq!(notes, ["1.14.0", "1.13.0"]);
    }

    #[test]
    fn a_package_manager_owns_its_binary() {
        let cargo = Path::new("/home/a/.cargo");
        for (exe, expected) in [
            (
                "/opt/homebrew/Cellar/arc/5.4.0/bin/arc",
                Some(Manager::Homebrew),
            ),
            (
                "/home/linuxbrew/.linuxbrew/Cellar/arc/5.4.0/bin/arc",
                Some(Manager::Homebrew),
            ),
            ("/home/a/.cargo/bin/arc", Some(Manager::Cargo)),
            ("/home/a/.local/bin/arc", None),
            ("/home/a/.cargo-other/bin/arc", None),
        ] {
            assert_eq!(Manager::of(Path::new(exe), Some(cargo)), expected, "{exe}");
        }
        assert_eq!(Manager::of(Path::new("/home/a/.cargo/bin/arc"), None), None);
    }

    fn archive() -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        let mut header = tar::Header::new_gnu();
        header.set_size(3);
        header.set_cksum();
        tar.append_data(&mut header, "arc", &b"new"[..]).unwrap();
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn a_wrong_checksum_is_refused() {
        let archive = archive();
        assert!(verify(&archive, &hex::encode(Sha256::digest(&archive))).is_ok());
        assert!(verify(&archive, &"0".repeat(64)).is_err());
    }

    #[test]
    fn unpack_and_replace_install_the_binary() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("arc");
        fs::write(&exe, b"old").unwrap();
        replace(&exe, &unpack(&archive()).unwrap(), "https://x").unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(
            fs::metadata(&exe).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
