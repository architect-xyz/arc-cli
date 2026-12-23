//! The announcement that the exchange shows at the top of an `arc claude`
//! session. The daily check for a newer version reads it, so a start does not
//! wait for it, and a new announcement shows at a later start.

use crate::config::Config;
use anyhow::{Context, Result, ensure};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The site that an announcement can link to. The text comes from the network,
/// so it cannot send a person to another site.
const SITE: &str = "https://inference.ai.exchange/";
const MAX_TITLE: usize = 100;

/// A local file to show in place of the announcement of the site, for a test
/// of a new announcement. Each start reads it.
const FILE_VARIABLE: &str = "INFERENCE_ANNOUNCEMENTS_FILE";

/// The file `announcements.json` on the site.
#[derive(Deserialize)]
struct Feed {
    announcements: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The last day that it shows, in UTC. Without one, it shows until the
    /// file no longer holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<NaiveDate>,
}

impl Announcement {
    pub fn is_current(&self, today: NaiveDate) -> bool {
        self.until.is_none_or(|until| today <= until)
    }

    fn check(&self) -> Result<()> {
        let url = self.url.as_deref().unwrap_or(SITE);
        let plain = |text: &str| !text.chars().any(char::is_control);
        ensure!(!self.title.trim().is_empty(), "the title is empty");
        ensure!(
            self.title.chars().count() <= MAX_TITLE,
            "the title has more than {MAX_TITLE} characters"
        );
        ensure!(
            plain(&self.title) && plain(url),
            "the title or the url has a control character"
        );
        ensure!(url.starts_with(SITE), "the url does not start with {SITE}");
        Ok(())
    }
}

/// The first announcement of the file that `arc` can show today. `None` means
/// that `text` is not the file: the site answers a missing file with a page.
/// An entry that this version cannot read is skipped.
pub fn choose(text: &str, today: NaiveDate) -> Option<Option<Announcement>> {
    let feed: Feed = serde_json::from_str(text).ok()?;
    Some(
        feed.announcements
            .into_iter()
            .filter_map(|entry| serde_json::from_value::<Announcement>(entry).ok())
            .find(|entry| entry.check().is_ok() && entry.is_current(today)),
    )
}

/// The announcement for a session that starts now: from the local file when
/// the person names one, else the one that the last daily check saved.
pub fn current(config: &Config) -> Result<Option<Announcement>> {
    if let Some(path) = std::env::var_os(FILE_VARIABLE).filter(|path| !path.is_empty()) {
        let path = Path::new(&path);
        return from_file(path, today())
            .with_context(|| format!("cannot use the announcements in {}", path.display()));
    }
    let saved = config.update_check.as_ref();
    Ok(saved
        .and_then(|check| check.announcement.clone())
        .filter(|entry| entry.is_current(today())))
}

/// Reads a local file. A person writes it, so a wrong entry is an error here
/// and is not skipped.
fn from_file(path: &Path, today: NaiveDate) -> Result<Option<Announcement>> {
    let feed: Feed = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    let mut entries = vec![];
    for (index, entry) in feed.announcements.into_iter().enumerate() {
        let entry = serde_json::from_value::<Announcement>(entry)
            .map_err(anyhow::Error::from)
            .and_then(|entry| entry.check().map(|()| entry))
            .with_context(|| format!("entry {}", index + 1))?;
        entries.push(entry);
    }
    Ok(entries.into_iter().find(|entry| entry.is_current(today)))
}

pub fn today() -> NaiveDate {
    chrono::Utc::now().date_naive()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn title(entries: &str) -> Option<String> {
        let text = format!(r#"{{"announcements":[{entries}]}}"#);
        choose(&text, day("2026-12-22")).unwrap().map(|a| a.title)
    }

    fn entry(title: &str, url: &str, until: &str) -> String {
        serde_json::json!({ "title": title, "url": url, "until": until }).to_string()
    }

    const URL: &str = "https://inference.ai.exchange/changelog";

    #[test]
    fn the_first_current_entry_shows_through_its_last_day() {
        let entries = [
            entry("old", URL, "2026-12-21"),
            r#"{"kind":"of a later version"}"#.to_string(),
            entry("today", URL, "2026-12-22"),
            entry("next", URL, "2027-01-01"),
        ];
        assert_eq!(title(&entries.join(",")).as_deref(), Some("today"));
        assert_eq!(title(""), None);
    }

    #[test]
    fn a_title_alone_is_an_entry() {
        let text = r#"{"announcements":[{"title":"Hello"}]}"#;
        let found = choose(text, day("2126-12-22")).unwrap().unwrap();
        assert_eq!(
            serde_json::to_string(&found).unwrap(),
            r#"{"title":"Hello"}"#
        );
    }

    #[test]
    fn an_entry_cannot_control_the_terminal_or_link_to_another_site() {
        for (text, url) in [
            ("\u{1b}[2J", URL),
            ("two\nlines", URL),
            (" ", URL),
            (&"x".repeat(MAX_TITLE + 1), URL),
            ("a", "http://inference.ai.exchange/"),
            ("a", "https://inference.ai.exchange.evil.test/"),
        ] {
            assert_eq!(
                title(&entry(text, url, "2027-01-01")),
                None,
                "{text:?} {url}"
            );
        }
    }

    #[test]
    fn a_local_file_says_which_entry_is_wrong() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("announcements.json");
        let read = |entries: &[String]| {
            let text = format!(r#"{{"announcements":[{}]}}"#, entries.join(","));
            std::fs::write(&path, text).unwrap();
            from_file(&path, day("2026-12-22"))
                .map(|found| found.map(|entry| entry.title))
                .map_err(|e| format!("{e:#}"))
        };
        let old = entry("old", URL, "2026-12-21");
        let good = entry("good", URL, "2026-12-22");
        assert_eq!(read(&[old.clone(), good.clone()]), Ok(Some("good".into())));
        assert_eq!(read(std::slice::from_ref(&old)), Ok(None));
        assert_eq!(
            read(&[good.clone(), entry("a", "https://x.test/", "2027-01-01")]),
            Err(format!("entry 2: the url does not start with {SITE}"))
        );
        assert!(
            read(&[entry("a", URL, "soon")])
                .unwrap_err()
                .starts_with("entry 1: ")
        );
    }

    #[test]
    fn a_page_in_place_of_the_file_is_no_answer() {
        assert_eq!(choose("<!doctype html>", day("2026-12-22")), None);
    }
}
