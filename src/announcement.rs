//! The announcement that the exchange shows at the top of an `arc claude`
//! session. The daily check for a newer version reads it, so a start does not
//! wait for it, and a new announcement shows at a later start.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// The site that an announcement can link to. The text comes from the network,
/// so it cannot send a person to another site.
const SITE: &str = "https://inference.ai.exchange/";
const MAX_TITLE: usize = 100;

/// The file `announcements.json` on the site.
#[derive(Deserialize)]
struct Feed {
    announcements: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    pub title: String,
    pub url: String,
    /// The last day that it shows, in UTC.
    pub until: NaiveDate,
}

impl Announcement {
    pub fn is_current(&self, today: NaiveDate) -> bool {
        today <= self.until
    }

    fn is_safe(&self) -> bool {
        let plain = |text: &str| !text.chars().any(char::is_control);
        !self.title.trim().is_empty()
            && self.title.chars().count() <= MAX_TITLE
            && plain(&self.title)
            && self.url.starts_with(SITE)
            && plain(&self.url)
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
            .find(|entry| entry.is_safe() && entry.is_current(today)),
    )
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
    fn a_page_in_place_of_the_file_is_no_answer() {
        assert_eq!(choose("<!doctype html>", day("2026-12-22")), None);
    }
}
