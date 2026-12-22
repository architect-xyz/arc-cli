//! The Claude Code config directory of `arc claude`.
//!
//! Claude Code saves a `/model` choice in its config directory. If both setups
//! used `~/.claude`, the next plain `claude` would send a model of the
//! exchange to Anthropic. So `arc claude` sets `CLAUDE_CONFIG_DIR` to a
//! directory that this crate owns. Each directory keeps its own settings,
//! history and default model. The parts that the person chose to share are
//! links to the plain directory, or `--settings` for the settings file.
//!
//! A `/model` choice in an Architect Inference session and `arc model` are one setting.
//! Each start writes its model to the settings file of the directory. All
//! sessions share that file, so [`Mark`] records the last value that `arc`
//! wrote or saved. A value that differs from the mark is a choice, and is saved
//! as `arc model` at the end of a session or before a start replaces it.

use crate::announcement;
use crate::config::{Config, Settings, Share};
use crate::harness::agents::claude::header::{self, Header};
use crate::ui::interactive;
use anyhow::{Context, Result};
use console::style;
use dialoguer::{MultiSelect, theme::ColorfulTheme};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};

/// Relative to the home directory, next to `arc`'s own config file.
const CONFIG_DIR: &str = ".config/arc/claude";

/// The directory before the rename. It holds the sessions of a person who used
/// `arc claude` then, so it stays in use while it is the only one.
const LEGACY_CONFIG_DIR: &str = ".config/liquid/claude";

/// The config directory of `arc claude` under `home`.
pub fn config_dir(home: &Path) -> PathBuf {
    let current = home.join(CONFIG_DIR);
    let legacy = home.join(LEGACY_CONFIG_DIR);
    if !current.exists() && legacy.exists() {
        legacy
    } else {
        current
    }
}

const MARK_FILE: &str = "arc-model.json";

/// Claude Code keeps a model of the exchange in its picker by this prefix.
/// The recipe sets each model variable with it.
const MODEL_PREFIX: &str = "cc.anthropic/";

/// The share for a start with no saved answer and no person to ask.
const DEFAULT_SHARE: [Share; 1] = [Share::Instructions];

/// The names that a share links, as they are in a config directory.
fn items(share: Share) -> &'static [&'static str] {
    match share {
        Share::Instructions => &["CLAUDE.md", "skills", "agents", "commands", "output-styles"],
        Share::Plugins => &["plugins"],
        Share::Settings => &[],
    }
}

/// The two config directories of Claude Code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dirs {
    /// The directory of `arc claude`.
    pub arc: PathBuf,
    /// The directory of a plain `claude`. The shared parts come from here.
    pub plain: PathBuf,
}

impl Dirs {
    pub fn from_env() -> Result<Self> {
        Self::resolve(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
    }

    /// A plain `claude` uses `CLAUDE_CONFIG_DIR` when it is absolute, else
    /// `~/.claude`. Inside a `arc claude` session the variable names the
    /// directory of this crate, so the plain directory is then `~/.claude`.
    pub fn resolve(env: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let home = PathBuf::from(env("HOME").context("HOME is not set")?);
        let arc = config_dir(&home);
        let plain = env("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute() && *dir != arc && *dir != home.join(LEGACY_CONFIG_DIR))
            .unwrap_or_else(|| home.join(".claude"));
        Ok(Self { arc, plain })
    }
}

/// What the plan of Claude Code needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeHome {
    /// The value of `CLAUDE_CONFIG_DIR`.
    pub dir: PathBuf,
    /// The settings file of a plain `claude`, for `--settings`, when the
    /// person shares it and it exists.
    pub settings: Option<PathBuf>,
    /// The header, when a person sees it.
    pub header: Option<Header>,
    /// Whether the start wrote its model in the settings file of `dir`. It does
    /// not write a file that is not plain JSON.
    pub tracks_model: bool,
}

impl ClaudeHome {
    /// Saves a `/model` choice as `arc model`. A failure is reported and
    /// does not stop the person, whose session has already ended.
    pub fn save_choice(&self, settings: &Settings) {
        if !self.tracks_model {
            return;
        }
        if let Err(e) = MarkFile::open(&self.dir)
            .and_then(|mut file| file.save_choice(&self.dir, &settings.path, When::SessionEnd))
        {
            eprintln!(
                "{} cannot save the /model choice: {e:#}",
                style("note:").yellow().bold()
            );
        }
    }
}

/// The last `model` value of the settings file that `arc` wrote or saved.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Mark {
    value: String,
    /// `arc model` at that time.
    saved: Option<String>,
    /// The models of the alias lines at the start. A mark that an older `arc`
    /// wrote has none.
    #[serde(default)]
    slots: Option<Slots>,
}

/// The models of the alias lines in the `/model` picker of Claude Code. When a
/// person picks one of these lines, Claude Code saves the alias, such as `opus`,
/// and not the model.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Slots {
    /// The model of `opus`.
    pub main: String,
    /// The model of `sonnet` and `haiku`.
    pub subagent: String,
}

impl Slots {
    /// The model of an alias such as `opus` or `opus[1m]`.
    fn model(&self, value: &str) -> Option<&str> {
        match value.split('[').next()? {
            "opus" => Some(&self.main),
            "sonnet" | "haiku" => Some(&self.subagent),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum When {
    Start,
    SessionEnd,
}

/// The file of the [`Mark`]. It is locked while it is open, so two sessions
/// cannot compare and write at the same time.
struct MarkFile(File);

impl MarkFile {
    fn open(dir: &Path) -> Result<Self> {
        let path = dir.join(MARK_FILE);
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .with_context(|| format!("cannot open {}", path.display()))?;
        file.lock()
            .with_context(|| format!("cannot lock {}", path.display()))?;
        Ok(Self(file))
    }

    /// `None` for a new file, or one that a stopped write left incomplete.
    fn read(&mut self) -> Result<Option<Mark>> {
        let mut text = String::new();
        self.0.rewind()?;
        self.0.read_to_string(&mut text)?;
        Ok(serde_json::from_str(&text).ok())
    }

    fn write(&mut self, mark: &Mark) -> Result<()> {
        self.0.set_len(0)?;
        self.0.rewind()?;
        self.0.write_all(&serde_json::to_vec(mark)?)?;
        Ok(())
    }

    /// Saves the value of the settings file as `arc model` in `config` when a
    /// person chose it. At a start, the choice can be older than a change of
    /// `arc model`, so that change wins.
    fn save_choice(&mut self, dir: &Path, config: &Path, when: When) -> Result<()> {
        let Some(mark) = self.read()? else {
            return Ok(());
        };
        let Some(value) = read_model(dir).filter(|value| *value != mark.value) else {
            return Ok(());
        };
        let slot = mark.slots.as_ref().and_then(|slots| slots.model(&value));
        let Some(model) = slot.map(str::to_string).or_else(|| from_claude(&value)) else {
            return Ok(());
        };
        let mut saved = Config::load(config)?;
        if when == When::Start && saved.model != mark.saved {
            return Ok(());
        }
        saved.model = Some(model.clone());
        saved.save(config)?;
        self.write(&Mark {
            value,
            saved: saved.model,
            slots: mark.slots,
        })?;
        eprintln!(
            "{} saved the /model choice {} as `arc model`",
            style("arc").color256(crate::ui::BLUE).bold(),
            style(&model).bold()
        );
        Ok(())
    }

    /// Writes the model of a start in the settings file and in the mark.
    /// Returns whether the settings file is plain JSON.
    fn start(&mut self, dir: &Path, config: &Path, model: &str, slots: Slots) -> Result<bool> {
        self.save_choice(dir, config, When::Start)?;
        let Some(value) = write_model(dir, model)? else {
            return Ok(false);
        };
        self.write(&Mark {
            value,
            saved: Config::load(config)?.model,
            slots: Some(slots),
        })?;
        Ok(true)
    }
}

fn read_model(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("settings.json")).ok()?;
    let root: Value = serde_json::from_str(&text).ok()?;
    Some(root.get("model")?.as_str()?.to_string())
}

/// `cc.anthropic/deepseek-v4.1-flash[1m]` gives `deepseek-v4.1-flash`. Claude
/// Code adds `[1m]` to mark a long window. A value with no prefix is an alias
/// of Claude Code, such as `opus`. A value that is not a model gives `None`.
pub fn from_claude(value: &str) -> Option<String> {
    let value = match value.strip_suffix(']').and_then(|v| v.rsplit_once('[')) {
        Some((base, _)) => base,
        None => value,
    };
    let name = value.strip_prefix(MODEL_PREFIX).unwrap_or(value);
    crate::harness::agents::claude::model(name).ok()
}

/// Sets `model` in the settings file of the directory and keeps every other
/// setting. Returns the value, or `None` when the file is not plain JSON.
fn write_model(dir: &Path, model: &str) -> Result<Option<String>> {
    let path = dir.join("settings.json");
    let mut root = match std::fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(Value::Object(root)) => root,
            _ => return Ok(None),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    };
    let value = format!("{MODEL_PREFIX}{model}");
    if root.get("model").and_then(Value::as_str) != Some(value.as_str()) {
        root.insert("model".to_string(), Value::String(value.clone()));
        std::fs::write(&path, serde_json::to_string_pretty(&root)? + "\n")
            .with_context(|| format!("cannot write {}", path.display()))?;
    }
    Ok(Some(value))
}

/// A change that [`link`] made, or a path that it did not touch.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Linked(PathBuf),
    Unlinked(PathBuf),
    /// A file or folder of the same name is in the way. It is not removed.
    Blocked(PathBuf),
}

/// Makes the directory, links each part of a chosen share, and removes the
/// links of a share that is no longer chosen. It removes only a link to the
/// plain directory, never a real file or folder.
pub fn link(dirs: &Dirs, shares: &[Share]) -> Result<Vec<Change>> {
    std::fs::create_dir_all(&dirs.arc)
        .with_context(|| format!("cannot create {}", dirs.arc.display()))?;
    let mut changes = vec![];
    for share in Share::ALL {
        for name in items(share) {
            let target = dirs.plain.join(name);
            let path = dirs.arc.join(name);
            let ours = std::fs::read_link(&path).is_ok_and(|to| to == target);
            let present = path.symlink_metadata().is_ok();
            if shares.contains(&share) {
                if ours {
                    continue;
                }
                if present {
                    changes.push(Change::Blocked(path));
                } else if target.exists() {
                    symlink(&target, &path)
                        .with_context(|| format!("cannot link {}", path.display()))?;
                    changes.push(Change::Linked(path));
                }
            } else if ours {
                std::fs::remove_file(&path)
                    .with_context(|| format!("cannot remove {}", path.display()))?;
                changes.push(Change::Unlinked(path));
            }
        }
    }
    Ok(changes)
}

#[cfg(unix)]
fn symlink(target: &Path, path: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, path)
}

#[cfg(not(unix))]
fn symlink(_target: &Path, _path: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "links need a Unix system",
    ))
}

/// Prepares the directory for one start of `arc claude` with `model` for
/// the main agent. The first start at a terminal asks what to share and saves
/// the answer.
pub fn prepare(settings: &Settings, model: &str, slots: Slots) -> Result<ClaudeHome> {
    let dirs = Dirs::from_env()?;
    let shares = match &settings.config.claude_share {
        Some(shares) => shares.clone(),
        None if interactive() => ask(settings, &dirs)?,
        None => DEFAULT_SHARE.to_vec(),
    };
    for change in link(&dirs, &shares)? {
        let tag = style("arc").color256(crate::ui::BLUE).bold();
        match change {
            Change::Linked(path) => eprintln!("{tag} linked {}", path.display()),
            Change::Unlinked(path) => eprintln!("{tag} unlinked {}", path.display()),
            Change::Blocked(path) => eprintln!(
                "{} {} is not a link, so it is not shared. Remove it to share it.",
                style("note:").yellow().bold(),
                path.display()
            ),
        }
    }
    let plain_settings = dirs.plain.join("settings.json");
    // The logo of Claude Code is a good header too, so a failure here does not
    // stop the start.
    let header = interactive()
        .then(|| header::write(&dirs.arc))
        .and_then(|written| {
            written
                .inspect_err(|e| {
                    eprintln!(
                        "{} cannot write the header of Claude Code: {e:#}",
                        style("note:").yellow().bold()
                    );
                })
                .ok()
        });
    Ok(ClaudeHome {
        header: header.map(|folder| Header {
            folder,
            announcement: settings
                .config
                .update_check
                .as_ref()
                .and_then(|check| check.announcement.clone())
                .filter(|a| a.is_current(announcement::today())),
        }),
        tracks_model: MarkFile::open(&dirs.arc)?.start(&dirs.arc, &settings.path, model, slots)?,
        dir: dirs.arc,
        settings: (shares.contains(&Share::Settings) && plain_settings.is_file())
            .then_some(plain_settings),
    })
}

/// Whether the Claude Code config directory `dir` holds the MCP server of the
/// exchange at user scope.
pub fn holds_server(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join(".claude.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .is_some_and(|v| v["mcpServers"][crate::commands::mcp::SERVER].is_object())
}

fn ask(settings: &Settings, dirs: &Dirs) -> Result<Vec<Share>> {
    eprintln!(
        "{} keeps the settings, history and /model choice of Architect Inference sessions in {}, \
         so a plain `claude` is not changed.",
        style("arc claude").bold(),
        dirs.arc.display()
    );
    let items: Vec<String> = Share::ALL
        .iter()
        .map(|share| format!("{:<13} {}", share.name(), style(share.describe()).dim()))
        .collect();
    let defaults: Vec<bool> = Share::ALL
        .iter()
        .map(|share| DEFAULT_SHARE.contains(share))
        .collect();
    let picked = MultiSelect::with_theme(&ColorfulTheme::default())
        .with_prompt(format!(
            "Share from {} (space selects, enter confirms)",
            dirs.plain.display()
        ))
        .items(&items)
        .defaults(&defaults)
        .interact()?;
    let shares: Vec<Share> = picked.iter().map(|&i| Share::ALL[i]).collect();
    let mut config = Config::load(&settings.path)?;
    config.claude_share = Some(shares.clone());
    config.save(&settings.path)?;
    eprintln!(
        "{} saved. Change it with `arc config claude-share`.",
        style("arc").color256(crate::ui::BLUE).bold()
    );
    Ok(shares)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::env;

    fn dirs(root: &Path) -> Dirs {
        let dirs = Dirs {
            arc: root.join("arc"),
            plain: root.join("plain"),
        };
        std::fs::create_dir_all(dirs.plain.join("skills")).unwrap();
        std::fs::write(dirs.plain.join("CLAUDE.md"), "rules").unwrap();
        std::fs::create_dir_all(dirs.plain.join("plugins")).unwrap();
        dirs
    }

    fn resolve(pairs: &'static [(&'static str, &'static str)]) -> Dirs {
        Dirs::resolve(env(pairs)).unwrap()
    }

    #[test]
    fn an_older_directory_stays_in_use_while_it_is_the_only_one() {
        let home = tempfile::tempdir().unwrap();
        let current = home.path().join(".config/arc/claude");
        let legacy = home.path().join(".config/liquid/claude");
        assert_eq!(config_dir(home.path()), current);
        std::fs::create_dir_all(&legacy).unwrap();
        assert_eq!(config_dir(home.path()), legacy);
        std::fs::create_dir_all(&current).unwrap();
        assert_eq!(config_dir(home.path()), current);
    }

    #[test]
    fn the_plain_directory_follows_claude_code() {
        assert_eq!(
            resolve(&[("HOME", "/h")]),
            Dirs {
                arc: PathBuf::from("/h/.config/arc/claude"),
                plain: PathBuf::from("/h/.claude"),
            }
        );
        assert_eq!(
            resolve(&[("HOME", "/h"), ("CLAUDE_CONFIG_DIR", "/work/claude")]).plain,
            PathBuf::from("/work/claude")
        );
        assert_eq!(
            resolve(&[("HOME", "/h"), ("CLAUDE_CONFIG_DIR", "rel")]).plain,
            PathBuf::from("/h/.claude"),
            "Claude Code does not accept a relative directory"
        );
        assert_eq!(
            resolve(&[
                ("HOME", "/h"),
                ("CLAUDE_CONFIG_DIR", "/h/.config/arc/claude/")
            ])
            .plain,
            PathBuf::from("/h/.claude"),
            "inside a liquid session the variable names the liquid directory"
        );
    }

    #[test]
    fn links_each_part_that_exists_once() {
        let root = tempfile::tempdir().unwrap();
        let dirs = dirs(root.path());
        let changes = link(&dirs, &[Share::Instructions]).unwrap();
        assert_eq!(
            changes,
            [
                Change::Linked(dirs.arc.join("CLAUDE.md")),
                Change::Linked(dirs.arc.join("skills")),
            ],
            "agents, commands and output-styles do not exist, and plugins is not chosen"
        );
        assert_eq!(
            std::fs::read_to_string(dirs.arc.join("CLAUDE.md")).unwrap(),
            "rules"
        );
        assert_eq!(link(&dirs, &[Share::Instructions]).unwrap(), []);
    }

    #[test]
    fn removes_only_its_own_links() {
        let root = tempfile::tempdir().unwrap();
        let dirs = dirs(root.path());
        link(&dirs, &[Share::Instructions, Share::Plugins]).unwrap();
        std::fs::remove_file(dirs.arc.join("skills")).unwrap();
        std::fs::create_dir(dirs.arc.join("skills")).unwrap();
        assert_eq!(
            link(&dirs, &[]).unwrap(),
            [
                Change::Unlinked(dirs.arc.join("CLAUDE.md")),
                Change::Unlinked(dirs.arc.join("plugins")),
            ]
        );
        assert!(dirs.arc.join("skills").is_dir(), "a real folder stays");
        assert!(dirs.plain.join("CLAUDE.md").is_file(), "the target stays");
    }

    #[test]
    fn a_value_of_claude_code_reads_as_an_arc_model() {
        assert_eq!(
            from_claude("cc.anthropic/deepseek-v4.1-flash[1m]").as_deref(),
            Some("deepseek-v4.1-flash")
        );
        assert_eq!(
            from_claude("cc.anthropic/byok-anthropic/claude-opus-5-5[1m]").as_deref(),
            Some("byok-anthropic/claude-opus-5-5"),
        );
        assert_eq!(
            from_claude("cc.anthropic/architect.auto:economy").as_deref(),
            Some("architect.auto:economy")
        );
        assert_eq!(from_claude("opus[1m]").as_deref(), Some("claude-opus-5-5"));
        assert_eq!(from_claude("default"), None);
    }

    /// The config directory and the config file of `arc`, with `glm-5.3`
    /// saved as `arc model`.
    struct Saved {
        root: tempfile::TempDir,
    }

    impl Saved {
        fn new() -> Self {
            let saved = Self {
                root: tempfile::tempdir().unwrap(),
            };
            saved.set_arc_model("glm-5.3");
            saved
        }

        fn dir(&self) -> &Path {
            self.root.path()
        }

        fn config(&self) -> PathBuf {
            self.dir().join("config.toml")
        }

        fn arc_model(&self) -> String {
            Config::load(&self.config()).unwrap().model.unwrap()
        }

        fn set_arc_model(&self, model: &str) {
            let mut config = Config::load(&self.config()).unwrap();
            config.model = Some(model.to_string());
            config.save(&self.config()).unwrap();
        }

        fn start(&self, model: &str) {
            let slots = Slots {
                main: model.to_string(),
                subagent: "architect.auto".to_string(),
            };
            let tracked =
                MarkFile::open(self.dir())
                    .unwrap()
                    .start(self.dir(), &self.config(), model, slots);
            assert!(tracked.unwrap());
        }

        fn end(&self) {
            MarkFile::open(self.dir())
                .unwrap()
                .save_choice(self.dir(), &self.config(), When::SessionEnd)
                .unwrap();
        }

        fn choose(&self, value: &str) {
            write_model(self.dir(), value).unwrap();
        }
    }

    #[test]
    fn only_a_model_that_changed_during_the_session_is_chosen() {
        let saved = Saved::new();
        std::fs::write(
            saved.dir().join("settings.json"),
            r#"{"model":"cc.anthropic/old-1","effortLevel":"high"}"#,
        )
        .unwrap();
        saved.start("glm-5.3-flash");
        let text = std::fs::read_to_string(saved.dir().join("settings.json")).unwrap();
        let root: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(root["model"], "cc.anthropic/glm-5.3-flash");
        assert_eq!(root["effortLevel"], "high", "other settings stay");
        saved.end();
        assert_eq!(saved.arc_model(), "glm-5.3", "an old value is not a choice");
        saved.choose("deepseek-v4.1-flash[1m]");
        saved.end();
        assert_eq!(saved.arc_model(), "deepseek-v4.1-flash");
    }

    #[test]
    fn a_slot_line_saves_the_model_of_the_slot() {
        let saved = Saved::new();
        saved.start("aion-2.0");
        std::fs::write(saved.dir().join("settings.json"), r#"{"model":"opus[1m]"}"#).unwrap();
        saved.end();
        assert_eq!(
            saved.arc_model(),
            "aion-2.0",
            "not the built-in alias `opus`"
        );
        std::fs::write(saved.dir().join("settings.json"), r#"{"model":"sonnet"}"#).unwrap();
        saved.end();
        assert_eq!(saved.arc_model(), "architect.auto");
    }

    #[test]
    fn a_choice_is_saved_before_another_start_replaces_it() {
        let saved = Saved::new();
        saved.start("glm-5.3");
        saved.choose("kimi-k3.1-pro");
        saved.start("gpt-6-astra");
        assert_eq!(saved.arc_model(), "kimi-k3.1-pro");
        saved.end();
        saved.end();
        assert_eq!(saved.arc_model(), "kimi-k3.1-pro");
    }

    #[test]
    fn a_choice_is_saved_once() {
        let saved = Saved::new();
        saved.start("glm-5.3");
        saved.start("glm-5.3");
        saved.choose("kimi-k3.1-pro");
        saved.end();
        saved.set_arc_model("gpt-6-astra");
        saved.end();
        assert_eq!(saved.arc_model(), "gpt-6-astra");
    }

    #[test]
    fn a_start_keeps_an_arc_model_that_changed_after_the_mark() {
        let saved = Saved::new();
        saved.start("glm-5.3");
        saved.choose("kimi-k3.1-pro");
        saved.set_arc_model("gpt-6-astra");
        saved.start("gpt-6-astra");
        saved.end();
        assert_eq!(saved.arc_model(), "gpt-6-astra");
    }

    #[test]
    fn a_settings_file_that_is_not_json_is_left_alone() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("settings.json"), "{ // note").unwrap();
        assert_eq!(write_model(root.path(), "x-1").unwrap(), None);
        assert_eq!(
            std::fs::read_to_string(root.path().join("settings.json")).unwrap(),
            "{ // note"
        );
    }

    #[test]
    fn a_real_file_in_the_way_is_kept() {
        let root = tempfile::tempdir().unwrap();
        let dirs = dirs(root.path());
        std::fs::create_dir_all(&dirs.arc).unwrap();
        std::fs::write(dirs.arc.join("CLAUDE.md"), "liquid rules").unwrap();
        let changes = link(&dirs, &[Share::Instructions]).unwrap();
        assert!(changes.contains(&Change::Blocked(dirs.arc.join("CLAUDE.md"))));
        assert_eq!(
            std::fs::read_to_string(dirs.arc.join("CLAUDE.md")).unwrap(),
            "liquid rules"
        );
    }
}
