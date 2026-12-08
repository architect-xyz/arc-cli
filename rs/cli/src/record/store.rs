//! The local queue of recorded prompts and the local consent record.
//!
//! One folder for each project holds both files. The files can hold secrets,
//! so only their owner can read them. A prompt stays here until the builder
//! reviews it.

use super::{notice, secrets};
use crate::config::write_private;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// What the builder decided about a prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Recorded. The builder has not decided.
    Pending,
    /// The builder approved it for upload.
    Kept,
    /// The builder removed it. The entry stays, so the same text is not
    /// recorded again.
    Dropped,
}

/// What the recorder saw around a prompt. These are counts and times only:
/// no tool result, answer or file name is kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    /// Requests that carried the prompt as the newest typed text. A turn of
    /// an agent sends one request for each step.
    pub requests: u32,
    /// The most tool results that one request held after the prompt.
    pub tool_calls: u32,
    /// Unix seconds of the newest request that carried the prompt.
    pub last_at: u64,
    /// One random id for each recording run, so a count of sessions is
    /// possible and no machine can be told apart.
    pub session: Option<String>,
    /// The tool that ran, such as `claude`.
    pub tool: Option<String>,
}

impl Activity {
    fn absorb(&mut self, seen: &Activity) -> bool {
        let before = self.clone();
        self.requests = self.requests.saturating_add(seen.requests);
        self.tool_calls = self.tool_calls.max(seen.tool_calls);
        self.last_at = self.last_at.max(seen.last_at);
        *self != before
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// A hash of the text, so one text has one entry.
    pub id: String,
    /// Unix seconds.
    pub at: u64,
    /// The job of the request that carried the prompt.
    pub job_id: String,
    pub model: Option<String>,
    pub text: String,
    /// The recorder cut the text.
    pub truncated: bool,
    /// The kinds of secret that the scan found. The upload skips a flagged
    /// prompt until the builder keeps it or redacts it.
    pub flags: Vec<String>,
    pub status: Status,
    /// The builder wants the prompt on the public page.
    pub public: bool,
    /// `arc record publish` sent the prompt, and the exchange has it.
    #[serde(default)]
    pub uploaded: bool,
    #[serde(default)]
    pub activity: Activity,
}

impl Entry {
    pub fn new(
        text: String,
        truncated: bool,
        model: Option<String>,
        job_id: String,
        at: u64,
    ) -> Self {
        Self {
            id: id_of(&text),
            at,
            job_id,
            model,
            flags: secrets::scan(&text),
            text,
            truncated,
            status: Status::Pending,
            public: false,
            uploaded: false,
            activity: Activity {
                requests: 1,
                last_at: at,
                ..Activity::default()
            },
        }
    }

    /// Seconds from the first request to the newest request of the prompt.
    pub fn active_secs(&self) -> u64 {
        self.activity.last_at.saturating_sub(self.at)
    }

    /// Replaces the secrets in the text, and scans the result again.
    pub fn redact(&mut self) {
        self.text = secrets::redact(&self.text);
        self.flags = secrets::scan(&self.text);
    }

    pub fn is_held(&self) -> bool {
        !self.flags.is_empty()
    }
}

/// The first 12 hex digits of the SHA-256 of the text.
pub fn id_of(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))[..12].to_string()
}

/// The record that a person gave consent on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consent {
    pub project: String,
    /// The version of the notice that the person read.
    pub notice: u32,
    /// Unix seconds.
    pub at: u64,
}

pub struct Store {
    dir: PathBuf,
}

/// How many entries of each kind a queue holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub pending: usize,
    pub kept: usize,
    pub dropped: usize,
    /// Entries that are not dropped and hold a flag.
    pub held: usize,
}

impl Store {
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The store of `slug`, in a folder next to the settings file. A store that
    /// the version before the rename made, in the sibling `liquid` folder, stays
    /// in use, so that the consent and the queue are not lost.
    pub fn of(settings_path: &Path, slug: &str) -> Self {
        let base = settings_path.parent().unwrap_or(Path::new("."));
        let dir = base.join("record").join(slug);
        let legacy = (base.file_name() == Some("arc".as_ref()))
            .then(|| base.with_file_name("liquid").join("record").join(slug))
            .filter(|legacy| !dir.exists() && legacy.exists());
        Self::at(legacy.unwrap_or(dir))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn queue_path(&self) -> PathBuf {
        self.dir.join("queue.jsonl")
    }

    fn consent_path(&self) -> PathBuf {
        self.dir.join("consent.json")
    }

    fn ensure_dir(&self) -> Result<()> {
        fs::create_dir_all(&self.dir)
            .with_context(|| format!("cannot create {}", self.dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    /// The consent, when a person gave it for the current notice.
    pub fn consent(&self) -> Option<Consent> {
        let text = fs::read_to_string(self.consent_path()).ok()?;
        let consent: Consent = serde_json::from_str(&text).ok()?;
        (consent.notice == notice::VERSION).then_some(consent)
    }

    pub fn give_consent(&self, project: &str, at: u64) -> Result<()> {
        self.ensure_dir()?;
        let consent = Consent {
            project: project.to_string(),
            notice: notice::VERSION,
            at,
        };
        write_private(
            &self.consent_path(),
            &serde_json::to_string_pretty(&consent)?,
        )
    }

    /// Removes the consent. The queue stays.
    pub fn withdraw_consent(&self) -> Result<()> {
        match fs::remove_file(self.consent_path()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(e).context("cannot remove the consent record")
            }
            _ => Ok(()),
        }
    }

    /// Removes the consent and the queue.
    pub fn forget(&self) -> Result<()> {
        match fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(e).context("cannot remove the recorded prompts")
            }
            _ => Ok(()),
        }
    }

    /// Every entry, oldest first. A line that does not parse is skipped.
    pub fn entries(&self) -> Vec<Entry> {
        let Ok(text) = fs::read_to_string(self.queue_path()) else {
            return vec![];
        };
        text.lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// Adds an entry unless one with the same text exists. Returns whether it
    /// added one. A dropped entry counts, so a dropped prompt does not return.
    /// A repeat adds its activity to the entry that the exchange does not
    /// have yet. The caller must not call this from two threads at once.
    pub fn add(&self, entry: &Entry) -> Result<bool> {
        let mut held = self.entries();
        if let Some(found) = held.iter_mut().find(|held| held.id == entry.id) {
            if !found.uploaded && found.activity.absorb(&entry.activity) {
                self.save(&held)?;
            }
            return Ok(false);
        }
        self.ensure_dir()?;
        let mut file = open_append(&self.queue_path())?;
        writeln!(file, "{}", serde_json::to_string(entry)?)?;
        Ok(true)
    }

    /// Replaces the queue through a temporary file.
    pub fn save(&self, entries: &[Entry]) -> Result<()> {
        self.ensure_dir()?;
        let mut text = String::new();
        for entry in entries {
            text += &serde_json::to_string(entry)?;
            text.push('\n');
        }
        let tmp = self.dir.join("queue.jsonl.tmp");
        write_private(&tmp, &text)?;
        fs::rename(&tmp, self.queue_path()).context("cannot write the queue")
    }

    /// The prompts that the builder kept and the exchange does not have yet.
    pub fn waiting_upload(&self) -> Vec<Entry> {
        self.entries()
            .into_iter()
            .filter(|entry| entry.status == Status::Kept && !entry.uploaded)
            .collect()
    }

    /// Marks the entries with these ids as sent.
    pub fn mark_uploaded(&self, ids: &[String]) -> Result<()> {
        let mut entries = self.entries();
        for entry in entries.iter_mut().filter(|e| ids.contains(&e.id)) {
            entry.uploaded = true;
        }
        self.save(&entries)
    }

    pub fn tally(&self) -> Tally {
        let mut tally = Tally::default();
        for entry in self.entries() {
            match entry.status {
                Status::Pending => tally.pending += 1,
                Status::Kept => tally.kept += 1,
                Status::Dropped => tally.dropped += 1,
            }
            if entry.status != Status::Dropped && entry.is_held() {
                tally.held += 1;
            }
        }
        tally
    }
}

#[cfg(unix)]
fn open_append(path: &Path) -> Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(not(unix))]
fn open_append(path: &Path) -> Result<fs::File> {
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path().join("record").join("corelight"));
        (dir, store)
    }

    fn entry(text: &str) -> Entry {
        Entry::new(
            text.to_string(),
            false,
            Some("m".into()),
            "job-1".into(),
            10,
        )
    }

    #[test]
    fn a_store_of_the_old_folder_stays_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("arc").join("config.toml");
        let legacy = dir.path().join("liquid").join("record").join("corelight");
        assert_eq!(
            Store::of(&settings, "corelight").dir(),
            dir.path().join("arc/record/corelight")
        );
        std::fs::create_dir_all(&legacy).unwrap();
        assert_eq!(Store::of(&settings, "corelight").dir(), legacy);
        std::fs::create_dir_all(dir.path().join("arc/record/corelight")).unwrap();
        assert_eq!(
            Store::of(&settings, "corelight").dir(),
            dir.path().join("arc/record/corelight")
        );
    }

    #[test]
    fn a_kept_prompt_waits_for_upload_until_it_is_marked_sent() {
        let (_dir, store) = store();
        store.add(&entry("one")).unwrap();
        store.add(&entry("two")).unwrap();
        let mut all = store.entries();
        all[0].status = Status::Kept;
        all[1].status = Status::Dropped;
        store.save(&all).unwrap();
        let waiting = store.waiting_upload();
        assert_eq!(waiting.len(), 1);
        store.mark_uploaded(&[waiting[0].id.clone()]).unwrap();
        assert!(store.waiting_upload().is_empty());
        assert!(store.entries()[0].uploaded);
    }

    #[test]
    fn a_repeated_prompt_adds_its_activity_until_it_is_uploaded() {
        let (_dir, store) = store();
        store.add(&entry("one")).unwrap();
        let mut again = entry("one");
        again.activity.tool_calls = 4;
        again.activity.last_at = 70;
        assert!(!store.add(&again).unwrap());
        let mut fewer = entry("one");
        fewer.activity.tool_calls = 2;
        fewer.activity.last_at = 30;
        store.add(&fewer).unwrap();
        let held = store.entries();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].activity.requests, 3);
        assert_eq!(held[0].activity.tool_calls, 4);
        assert_eq!(held[0].active_secs(), 60);
        store.mark_uploaded(&[held[0].id.clone()]).unwrap();
        store.add(&again).unwrap();
        assert_eq!(store.entries()[0].activity.requests, 3);
    }

    #[test]
    fn the_tally_counts_each_kind_and_the_held_ones() {
        let (_dir, store) = store();
        store.add(&entry("one")).unwrap();
        store
            .add(&entry("two with password=hunter2hunter2"))
            .unwrap();
        store.add(&entry("three")).unwrap();
        let mut all = store.entries();
        all[2].status = Status::Dropped;
        all[0].status = Status::Kept;
        store.save(&all).unwrap();
        assert_eq!(
            store.tally(),
            Tally {
                pending: 1,
                kept: 1,
                dropped: 1,
                held: 1
            }
        );
    }

    #[test]
    fn consent_is_for_one_notice_version_and_can_be_withdrawn() {
        let (_dir, store) = store();
        assert!(store.consent().is_none());
        store.give_consent("corelight", 5).unwrap();
        assert_eq!(store.consent().unwrap().project, "corelight");
        store.save(&[entry("kept after withdraw")]).unwrap();
        store.withdraw_consent().unwrap();
        assert!(store.consent().is_none());
        assert_eq!(store.entries().len(), 1, "withdraw keeps the queue");
        store.forget().unwrap();
        assert!(store.entries().is_empty());
        store.forget().unwrap();
    }
}
