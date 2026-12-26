//! Add-ons: programs that `arc enable` downloads and `arc <add-on>` starts.
//!
//! `arc` holds the names of its add-ons and none of their code. It starts an
//! add-on only from its own data folder. A program of the same name on `PATH`
//! never runs, because an add-on gets a key.

use crate::config::{Settings, write_atomic};
use crate::harness::env::Env;
use crate::harness::{BASE_URL_VAR, KEY_VAR};
use crate::release::{self, Assets};
use crate::ui::{self, Spinner};
use crate::{key_check, launch};
use anyhow::{Context, Result, anyhow, bail};
use clap::ValueEnum;
use console::style;
use reqwest::StatusCode;
use reqwest::header::CONTENT_TYPE;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// The version of the contract between `arc` and an add-on: the variables in
/// [`environment`]. Increase it when an old add-on cannot run with them.
const PROTOCOL: u32 = 1;

const PROTOCOL_VAR: &str = "INFERENCE_ADDON_PROTOCOL";

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Addon {
    Compute,
    Provider,
}

impl Addon {
    pub const ALL: [Self; 2] = [Self::Compute, Self::Provider];

    pub fn name(self) -> &'static str {
        match self {
            Self::Compute => "compute",
            Self::Provider => "provider",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Compute => "Commands for Architect Compute",
            Self::Provider => "Commands for a provider, a seller of inference",
        }
    }

    pub fn find(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|addon| addon.name() == name)
    }

    fn program(self) -> String {
        format!("arc-{}", self.name())
    }
}

/// The newest release of an add-on, as the release site states it.
#[derive(Deserialize)]
struct Release {
    version: String,
    protocol: u32,
    assets: Assets,
}

/// The release that is installed. `arc` writes this record after the program,
/// so the record never names a program that is not complete.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Installed {
    version: Version,
    protocol: u32,
}

/// The folder of one add-on.
struct Store {
    addon: Addon,
    dir: PathBuf,
}

impl Store {
    fn open(addon: Addon) -> Result<Self> {
        let dir = data_dir(&|name| std::env::var(name).ok())?;
        Ok(Self {
            addon,
            dir: dir.join("addons").join(addon.name()),
        })
    }

    fn record(&self) -> PathBuf {
        self.dir.join("installed.json")
    }

    /// Each version has its own file, so an update does not change a program
    /// that runs.
    fn program(&self, version: &Version) -> PathBuf {
        self.dir.join(format!("{}-{version}", self.addon.program()))
    }

    /// `None` when the add-on is not enabled. A record that this `arc` cannot
    /// read, or one with no program, is the same, so `arc enable` repairs it.
    fn installed(&self) -> Option<Installed> {
        let text = fs::read_to_string(self.record()).ok()?;
        let installed: Installed = serde_json::from_str(&text).ok()?;
        self.program(&installed.version)
            .is_file()
            .then_some(installed)
    }

    fn install(&self, installed: &Installed, binary: &[u8]) -> Result<()> {
        let program = self.program(&installed.version);
        fs::create_dir_all(&self.dir)
            .and_then(|()| release::place(&program, binary))
            .with_context(|| format!("cannot write {}", program.display()))?;
        write_atomic(&self.record(), &serde_json::to_string(installed)?, false)?;
        self.remove_old(&program);
        Ok(())
    }

    /// Removes the programs of other versions. An error leaves only a file
    /// that `arc` does not start.
    fn remove_old(&self, keep: &Path) {
        let prefix = format!("{}-", self.addon.program());
        for entry in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            if entry.path() != keep && entry.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// `$XDG_DATA_HOME/arc`, else `~/.local/share/arc`. A relative path is not
/// used, because a program in the current folder could then get the key.
fn data_dir(env: &impl Fn(&str) -> Option<String>) -> Result<PathBuf> {
    let absolute = |name| env(name).map(PathBuf::from).filter(|p| p.is_absolute());
    absolute("XDG_DATA_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/share")))
        .map(|dir| dir.join("arc"))
        .context("cannot find a data directory: set HOME")
}

pub fn list() -> Result<()> {
    let mut rows = vec![];
    for addon in Addon::ALL {
        let state = match Store::open(addon)?.installed() {
            Some(installed) => installed.version.to_string(),
            None => "not enabled".to_string(),
        };
        rows.push(vec![addon.name().into(), state, addon.about().into()]);
    }
    println!("{}", ui::table(&["add-on", "version", "about"], &rows));
    println!("\nAdd one with `arc enable <add-on>`.");
    Ok(())
}

pub async fn enable(addon: Addon) -> Result<()> {
    if !install_newest(addon).await? {
        return Ok(());
    }
    println!(
        "{} is enabled: run `arc {} --help`",
        addon.name(),
        addon.name()
    );
    Ok(())
}

pub fn disable(addon: Addon) -> Result<()> {
    let store = Store::open(addon)?;
    match fs::remove_dir_all(&store.dir) {
        Ok(()) => println!("{} is disabled", addon.name()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            println!("{} is not enabled", addon.name());
        }
        Err(e) => {
            return Err(e).with_context(|| format!("cannot remove {}", store.dir.display()));
        }
    }
    Ok(())
}

pub fn any_enabled() -> bool {
    Addon::ALL
        .into_iter()
        .any(|addon| Store::open(addon).is_ok_and(|store| store.installed().is_some()))
}

/// Updates each enabled add-on. An add-on that fails keeps its version and
/// does not stop the others.
pub async fn update_enabled() -> Result<()> {
    let mut failed = vec![];
    for addon in Addon::ALL {
        if Store::open(addon)?.installed().is_none() {
            continue;
        }
        if let Err(e) = install_newest(addon).await {
            eprintln!("{} {e:#}", style("error:").red().bold());
            failed.push(addon.name());
        }
    }
    if !failed.is_empty() {
        bail!("cannot update {}", failed.join(", "));
    }
    Ok(())
}

/// Installs the newest release, if it is not installed. Returns whether it
/// installed one.
async fn install_newest(addon: Addon) -> Result<bool> {
    let store = Store::open(addon)?;
    let name = addon.name();
    let http = release::http(release::DOWNLOAD_TIMEOUT)?;
    let spinner = Spinner::start(format!("checking for a release of {name}"));
    let release = newest(&http, addon).await?;
    drop(spinner);
    let version = release::parse(&release.version)?;
    if let Some(installed) = store.installed()
        && installed.version >= version
        && installed.protocol == PROTOCOL
    {
        println!("{name} {} is up to date", installed.version);
        return Ok(false);
    }
    if release.protocol > PROTOCOL {
        bail!("{name} {version} needs a newer arc: run `arc update`");
    }
    if release.protocol < PROTOCOL {
        bail!("{name} has no release for this arc yet");
    }
    let asset = release
        .assets
        .get(release::TARGET)
        .with_context(|| format!("{name} {version} has no build for {}", release::TARGET))?;
    let label = format!("{name} {version}");
    let binary = release::download(&http, asset, &addon.program(), &label).await?;
    let installed = Installed {
        version,
        protocol: release.protocol,
    };
    store.install(&installed, &binary)?;
    eprintln!(
        "  {} installed {}",
        style("✓").green(),
        style(store.program(&installed.version).display()).dim()
    );
    Ok(true)
}

async fn newest(http: &reqwest::Client, addon: Addon) -> Result<Release> {
    let name = addon.name();
    let url = format!("{}/addons/{name}/latest.json", release::origin());
    let no_release = || anyhow!("{name} has no release yet");
    let response = release::get(http, &url).await.map_err(|e| {
        let status = e.downcast_ref::<reqwest::Error>().and_then(|e| e.status());
        if status == Some(StatusCode::NOT_FOUND) {
            no_release()
        } else {
            e
        }
    })?;
    // The site answers a path that does not exist with its HTML page.
    let html = response
        .headers()
        .get(CONTENT_TYPE)
        .is_some_and(|value| value.as_bytes().starts_with(b"text/html"));
    if html {
        return Err(no_release());
    }
    response
        .json()
        .await
        .with_context(|| format!("cannot read {url}"))
}

/// Starts the add-on with the arguments as the person typed them, and returns
/// its exit code.
pub async fn run(settings: &Settings, addon: Addon, args: &[String]) -> Result<i32> {
    let name = addon.name();
    let store = Store::open(addon)?;
    let installed = store
        .installed()
        .with_context(|| format!("{name} is not enabled: run `arc enable {name}`"))?;
    if installed.protocol != PROTOCOL {
        bail!(
            "{name} {} does not work with this arc: run `arc update`",
            installed.version
        );
    }
    let program = store.program(&installed.version);
    let key = if settings.api_key.is_some() && !asks_for_help(args) {
        Some(key_check::checked_key(settings).await?)
    } else {
        None
    };
    launch::run_addon(settings, name, &program, args, key, |key| {
        environment(settings, key)
    })
    .await
}

/// Help needs no key, so it also works with no connection.
fn asks_for_help(args: &[String]) -> bool {
    matches!(args, [arg] if matches!(arg.as_str(), "--help" | "-h" | "--version" | "-V"))
}

fn environment(settings: &Settings, key: Option<&str>) -> Env {
    let mut env = Env::default();
    env.set(PROTOCOL_VAR, PROTOCOL.to_string());
    env.set(BASE_URL_VAR, &settings.base_url);
    for (name, value) in [
        (KEY_VAR, key),
        ("INFERENCE_ACCOUNT_URL", settings.account_url.as_deref()),
        ("INFERENCE_WORKSPACE", settings.signed_in_workspace()),
    ] {
        match value {
            Some(value) => env.set(name, value),
            None => env.clear(name),
        }
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_folder_is_always_an_absolute_path() {
        let dir = |xdg: Option<&str>, home: Option<&str>| {
            data_dir(&|name| {
                let value = if name == "HOME" { home } else { xdg };
                value.map(str::to_string)
            })
            .ok()
        };
        assert_eq!(dir(Some("/d"), Some("/h")), Some("/d/arc".into()));
        for xdg in [None, Some(""), Some("."), Some("data")] {
            assert_eq!(
                dir(xdg, Some("/h")),
                Some("/h/.local/share/arc".into()),
                "{xdg:?}"
            );
        }
        assert_eq!(dir(None, Some("home")), None);
    }

    #[test]
    fn an_add_on_never_hides_a_tool() {
        for addon in Addon::ALL {
            assert!(launch::find_tool(addon.name()).is_err(), "{addon:?}");
        }
    }

    #[test]
    fn an_install_replaces_the_old_version_and_a_lost_program_is_not_enabled() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            addon: Addon::Compute,
            dir: dir.path().join("compute"),
        };
        assert_eq!(store.installed(), None);
        for version in ["0.1.0", "0.2.0"] {
            let installed = Installed {
                version: release::parse(version).unwrap(),
                protocol: PROTOCOL,
            };
            store.install(&installed, b"x").unwrap();
            assert_eq!(store.installed(), Some(installed));
        }
        assert_eq!(fs::read_dir(&store.dir).unwrap().count(), 2);
        fs::remove_file(store.dir.join("arc-compute-0.2.0")).unwrap();
        assert_eq!(store.installed(), None);
    }
}
