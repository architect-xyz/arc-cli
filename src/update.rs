//! `arc update`, and the line that says a newer version exists.

use crate::addons;
use crate::announcement::{self, Announcement};
use crate::config::{Config, UpdateCheck};
use crate::release::{self, Assets, TARGET, get, parse};
use crate::ui::Spinner;
use anyhow::{Context, Result, bail};
use console::style;
use semver::Version;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::task::JoinHandle;

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const DAY: u64 = 24 * 3600;

#[derive(Deserialize)]
struct Release {
    version: String,
    /// Archives that also hold `liquid`, the old name, which an old version installs.
    assets: Assets,
    /// Archives that hold only `arc`. A release before them does not have this field.
    #[serde(default)]
    arc_assets: Assets,
    /// The CLI's changes in each release, by version.
    #[serde(default)]
    changes: BTreeMap<String, Vec<String>>,
}

/// Updates `arc`, then the add-ons. The new `arc` updates them, because a new
/// add-on can need it.
pub async fn run(addons_only: bool) -> Result<()> {
    if addons_only {
        return addons::update_enabled().await;
    }
    let Some(exe) = update_arc().await? else {
        return addons::update_enabled().await;
    };
    if !addons::any_enabled() {
        return Ok(());
    }
    let status = tokio::process::Command::new(&exe)
        .args(["update", "--addons-only"])
        .status()
        .await
        .with_context(|| format!("cannot start {}", exe.display()))?;
    if !status.success() {
        bail!("arc is updated, but an add-on is not. Run `arc update` to try again.");
    }
    Ok(())
}

/// Returns the path of the new `arc`, or `None` when `arc` is up to date.
async fn update_arc() -> Result<Option<PathBuf>> {
    let origin = release::origin();
    let http = release::http(release::DOWNLOAD_TIMEOUT)?;
    println!();
    let spinner = Spinner::start("checking for a new version");
    let newest: Release = get(&http, &format!("{origin}/latest.json"))
        .await?
        .json()
        .await?;
    drop(spinner);
    let (current, latest) = (parse(CURRENT)?, parse(&newest.version)?);
    if latest <= current {
        println!(
            "  {} arc {} is up to date\n",
            style("✓").green().bold(),
            style(&current).bold()
        );
        return Ok(None);
    }
    let asset = newest
        .arc_assets
        .get(TARGET)
        .or_else(|| newest.assets.get(TARGET))
        .with_context(|| {
            format!(
                "arc has no build for {TARGET}. See {origin}/install.sh for the systems it supports."
            )
        })?;
    let exe = std::env::current_exe()
        .and_then(fs::canonicalize)
        .context("cannot find the path of arc")?;
    let binary = release::download(&http, asset, "arc", &format!("arc {latest}")).await?;
    replace(&exe, &binary, &origin)?;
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
    let notes = notes(&newest.changes, &current, &latest);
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
    Ok(Some(exe))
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

fn replace(exe: &Path, binary: &[u8], origin: &str) -> Result<()> {
    let dir = exe.parent().context("the path of arc has no directory")?;
    if let Err(e) = release::place(exe, binary) {
        bail!(
            "cannot write to {dir}: {e}. Run this command instead:\n  \
             curl -fsSL {origin}/install.sh | sudo INFERENCE_INSTALL_DIR={dir} bash",
            dir = dir.display()
        );
    }
    Ok(())
}

/// What a new check found. `None` is an answer that did not come.
#[derive(Default)]
struct Fresh {
    latest: Option<String>,
    announcement: Option<Option<Announcement>>,
}

/// Shows the newest version that the last check found. If that check is a day
/// old or more, a new check runs while the command runs, so it adds no wait to
/// most commands.
pub struct Notice {
    saved: Option<String>,
    refresh: Option<JoinHandle<Fresh>>,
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
        let refresh = due(check.map(|c| c.at), unix_now()).then(|| tokio::spawn(fetch()));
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
            let fresh = fresh.ok().and_then(Result::ok).unwrap_or_default();
            latest = fresh.latest.or(latest);
            // Load the file again, because the command can have changed it.
            if let Ok(mut config) = Config::load(config_path) {
                let saved = config.update_check.take().and_then(|c| c.announcement);
                config.update_check = Some(UpdateCheck {
                    at: unix_now(),
                    latest: latest.clone(),
                    announcement: fresh.announcement.unwrap_or(saved),
                });
                let _ = config.save(config_path);
            }
        }
        if let Some(latest) = latest.filter(|latest| newer(CURRENT, latest)) {
            eprintln!(
                "{}",
                style(format!("arc {latest} is available: run `arc update`")).yellow()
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

async fn fetch() -> Fresh {
    let Ok(http) = release::http(Duration::from_millis(1500)) else {
        return Fresh::default();
    };
    let read = async |file: &str| {
        let answer = get(&http, &format!("{}/{file}", release::origin())).await;
        answer.ok()?.text().await.ok()
    };
    let (latest, feed) = tokio::join!(read("latest.txt"), read("announcements.json"));
    Fresh {
        latest: latest.and_then(|text| parse(&text).ok().map(|v| v.to_string())),
        announcement: feed.and_then(|text| announcement::choose(&text, announcement::today())),
    }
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
}
