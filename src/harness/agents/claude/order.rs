//! The model that `arc claude` starts with when no argument names one.
//!
//! The order is the order of Claude Code, with one rule: a setting that a
//! plain `claude` also reads does not count. A person can use a plain `claude`
//! with Anthropic at the same time, and the model of one must not change the
//! other. So the variables of the shell, the `.claude` folders and
//! `~/.claude` do not count, and the settings of `arc` take their place.

use crate::claude_home::from_claude;
use serde_json::Value;
use std::path::Path;

/// How Claude Code gets its main model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Start {
    /// In the environment.
    #[default]
    Environment,
    /// As its `--model` flag also, because a settings file can replace the
    /// environment but not the flag.
    Flag,
    /// From the session that it resumes.
    Restored,
}

/// The model that the arguments of Claude Code give, and how Claude Code gets
/// it. `None` leaves the choice to the saved settings of `arc`.
pub fn find(args: &[String], dir: &Path, config_dir: &Path) -> (Option<String>, Start) {
    let given = given_settings(args, dir);
    let model = |value: &Value| value.as_str().and_then(from_claude);
    if let Some(variable) = model(&given["env"]["ANTHROPIC_MODEL"]) {
        return (Some(variable), Start::Flag);
    }
    if let Some(resume) = Resume::of(args) {
        return (resume.model(config_dir, dir), Start::Restored);
    }
    (model(&given["model"]), Start::Flag)
}

/// Whether the arguments give Claude Code a model. `arc` then adds no flag.
pub fn names_model(args: &[String]) -> bool {
    !values(args, &["--model"]).is_empty()
}

/// The `--settings` of the person: a file or JSON text. Claude Code uses the
/// last one. A file that is missing or not JSON sets nothing.
fn given_settings(args: &[String], dir: &Path) -> Value {
    let Some(text) = values(args, &["--settings"]).pop().flatten() else {
        return Value::Null;
    };
    if text.trim_start().starts_with('{') {
        return serde_json::from_str(text).unwrap_or_default();
    }
    std::fs::read_to_string(dir.join(text))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// The value of each flag of `names`: `--flag value`, `--flag=value`, or
/// `None` for a flag with no value.
fn values<'a>(args: &'a [String], names: &[&str]) -> Vec<Option<&'a str>> {
    let args: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .take_while(|arg| *arg != "--")
        .collect();
    args.iter()
        .enumerate()
        .filter_map(|(i, arg)| {
            let (name, value) = match arg.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (*arg, None),
            };
            names.contains(&name).then(|| {
                value.or_else(|| {
                    args.get(i + 1)
                        .copied()
                        .filter(|next| !next.starts_with('-'))
                })
            })
        })
        .collect()
}

/// A session that Claude Code resumes. Claude Code restores the model that the
/// session asked for.
#[derive(Debug, PartialEq, Eq)]
enum Resume<'a> {
    Latest,
    Id(&'a str),
    /// The person picks the session inside Claude Code.
    Unknown,
}

impl<'a> Resume<'a> {
    fn of(args: &'a [String]) -> Option<Self> {
        if let Some(value) = values(args, &["--resume", "-r"]).pop() {
            return Some(match value {
                Some(id) if uuid::Uuid::parse_str(id).is_ok() => Self::Id(id),
                _ => Self::Unknown,
            });
        }
        (!values(args, &["--continue", "-c"]).is_empty()).then_some(Self::Latest)
    }

    /// The model that the session asked for last. `arc` reads it only to set
    /// the cap and the window, so `None` is safe.
    fn model(&self, config_dir: &Path, dir: &Path) -> Option<String> {
        let projects = config_dir.join("projects");
        let path = match self {
            Self::Unknown => return None,
            Self::Id(id) => std::fs::read_dir(projects)
                .ok()?
                .flatten()
                .map(|folder| folder.path().join(format!("{id}.jsonl")))
                .find(|path| path.is_file())?,
            Self::Latest => std::fs::read_dir(projects.join(folder_name(dir)))
                .ok()?
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|e| e == "jsonl"))
                .max_by_key(|path| path.metadata().and_then(|m| m.modified()).ok())?,
        };
        let text = std::fs::read_to_string(path).ok()?;
        text.lines().rev().find_map(|line| {
            let line: Value = serde_json::from_str(line).ok()?;
            let model = line["requestedModel"].as_str()?;
            (line["isSidechain"] != true).then(|| from_claude(model))?
        })
    }
}

/// The folder in which Claude Code keeps the sessions of `dir`.
fn folder_name(dir: &Path) -> String {
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    dir.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "09edd378-5c44-47b5-bf03-97c89a22cc66";

    fn found(args: &[&str], root: &Path) -> (Option<String>, Start) {
        let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        find(&args, &root.join("repo"), &root.join("config"))
    }

    fn root() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("repo")).unwrap();
        root
    }

    #[test]
    fn the_given_settings_follow_the_order_of_claude_code() {
        let root = root();
        let model = r#"{"model":"cc.anthropic/given-1[1m]"}"#;
        let env = r#"{"model":"given-1","env":{"ANTHROPIC_MODEL":"kimi"}}"#;
        std::fs::write(root.path().join("repo/s.json"), model).unwrap();
        let given = |name: &str| (Some(name.to_string()), Start::Flag);
        assert_eq!(found(&["-p", "hi"], root.path()), (None, Start::Flag));
        assert_eq!(found(&["--settings", model], root.path()), given("given-1"));
        assert_eq!(found(&["--settings=s.json"], root.path()), given("given-1"));
        assert_eq!(
            found(&["--settings", model, "-c"], root.path()),
            (None, Start::Restored),
            "a session beats the model of a settings file"
        );
        assert_eq!(
            found(&["--settings", env, "-c"], root.path()),
            given("kimi-k3.1-pro"),
            "a session does not beat the variable"
        );
    }

    #[test]
    fn the_model_that_a_session_asked_for_is_read_from_its_transcript() {
        let root = root();
        let folder = root
            .path()
            .join("config/projects")
            .join(folder_name(&root.path().join("repo")));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join(format!("{ID}.jsonl")),
            concat!(
                r#"{"requestedModel":"cc.anthropic/old-1","message":{"model":"served-0"}}"#,
                "\n",
                r#"{"requestedModel":"cc.anthropic/glm-5.3:web[1m]","message":{"model":"served-1"}}"#,
                "\n",
                r#"{"isSidechain":true,"requestedModel":"cc.anthropic/subagent-1"}"#,
                "\n",
            ),
        )
        .unwrap();
        let restored = (Some("glm-5.3:web".to_string()), Start::Restored);
        for args in [&["--resume", ID][..], &["-c"], &[&format!("--resume={ID}")]] {
            assert_eq!(found(args, root.path()), restored, "{args:?}");
        }
        for args in [&["--resume"][..], &["-r", "a name"]] {
            assert_eq!(
                found(args, root.path()),
                (None, Start::Restored),
                "{args:?}: the person picks the session"
            );
        }
    }

    #[test]
    fn an_argument_after_a_double_dash_is_a_prompt() {
        let root = root();
        assert_eq!(
            found(&["-p", "--", "--resume"], root.path()),
            (None, Start::Flag)
        );
    }
}
