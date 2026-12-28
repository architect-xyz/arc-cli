//! Release files: a download that `arc update` and `arc enable` check and
//! install.

use crate::ui::Spinner;
use anyhow::{Context, Result, bail};
use console::style;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

pub const TARGET: &str = env!("INFERENCE_TARGET");
pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

/// The archive of one target triple.
#[derive(Debug, Deserialize)]
pub struct Asset {
    /// The path under [`origin`].
    pub path: String,
    pub sha256: String,
}

pub type Assets = BTreeMap<String, Asset>;

/// The installer reads the same variable.
pub fn origin() -> String {
    std::env::var("INFERENCE_CLI_URL").map_or_else(
        |_| "https://inference.ai.exchange/cli".into(),
        |url| url.trim_end_matches('/').into(),
    )
}

pub fn parse(version: &str) -> Result<Version> {
    let version = version.trim();
    Version::parse(version.strip_prefix('v').unwrap_or(version))
        .with_context(|| format!("{version:?} is not a version"))
}

pub fn http(timeout: Duration) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent(concat!("arc-cli/", env!("CARGO_PKG_VERSION")))
        .timeout(timeout)
        .build()?)
}

pub async fn get(http: &reqwest::Client, url: &str) -> Result<reqwest::Response> {
    http.get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .with_context(|| format!("cannot download {url}"))
}

/// Downloads the archive, checks it, and returns the file `program` in it.
/// `label` names the release for the person, such as `arc 1.2.3`.
pub async fn download(
    http: &reqwest::Client,
    asset: &Asset,
    program: &str,
    label: &str,
) -> Result<Vec<u8>> {
    let spinner = Spinner::start(format!("downloading {label}"));
    let archive = get(http, &format!("{}/{}", origin(), asset.path))
        .await?
        .bytes()
        .await?;
    verify(&archive, &asset.sha256)?;
    spinner.finish(format!(
        "downloaded {label} {}",
        style(format!("· {:.1} MB · {TARGET}", archive.len() as f64 / 1e6)).dim()
    ));
    eprintln!("  {} checksum verified", style("✓").green());
    unpack(&archive, program)
}

fn verify(archive: &[u8], sha256: &str) -> Result<()> {
    if hex::encode(Sha256::digest(archive)) != sha256 {
        bail!("the download does not match its checksum. Nothing was installed.");
    }
    Ok(())
}

fn unpack(archive: &[u8], program: &str) -> Result<Vec<u8>> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar.entries()? {
        let mut entry = entry?;
        if entry
            .path()?
            .file_name()
            .is_some_and(|name| name == program)
        {
            let mut binary = vec![];
            entry.read_to_end(&mut binary)?;
            return Ok(binary);
        }
    }
    bail!("the download has no file named {program}")
}

/// Writes an executable file. The temporary file is in the same directory
/// because a rename is atomic only within one file system. If a step fails,
/// the old file stays.
pub fn place(path: &Path, binary: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_file_name(format!(".arc-update-{}", std::process::id()));
    let result = fs::write(&tmp, binary)
        .and_then(|()| fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)))
        .and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn unpack_and_place_install_the_binary() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("arc");
        fs::write(&exe, b"old").unwrap();
        assert!(unpack(&archive(), "arc-provider").is_err());
        place(&exe, &unpack(&archive(), "arc").unwrap()).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(
            fs::metadata(&exe).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
