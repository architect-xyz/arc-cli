//! The header of an `arc claude` session: a Claude Code plugin that draws the
//! Architect mark, the models and the folder in place of the Claude Code logo.
//!
//! A Claude Code that does not know the `Welcome` component, such as 2.1.303,
//! ignores the plugin and draws its own logo.

use super::super::super::env::Env;
use anyhow::{Context, Result};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The folder of the plugin in the config directory of `arc claude`.
const FOLDER: &str = "arc-header";

const FILES: [(&str, &str); 3] = [
    (
        ".claude-plugin/plugin.json",
        include_str!("header/.claude-plugin/plugin.json"),
    ),
    ("hooks/hooks.json", include_str!("header/hooks/hooks.json")),
    (
        "hooks/register.tsx",
        include_str!("header/hooks/register.tsx"),
    ),
];

/// Claude Code loads each plugin folder of this list. A `--plugin-dir` flag
/// does the same, but `arc` would then warn a person who passes their own.
const PLUGINS_VARIABLE: &str = "CLAUDE_CODE_PLUGIN_DIRS";

/// The plugin reads the subagent model here, because Claude Code gives a
/// header the main model only.
const SUBAGENT_VARIABLE: &str = "INFERENCE_CLAUDE_SUBAGENT";

/// Writes the plugin in the config directory `dir` and returns its folder.
/// A file that is already right stays, because a running session loads the
/// plugin again when a file changes.
pub fn write(dir: &Path) -> Result<PathBuf> {
    let folder = dir.join(FOLDER);
    for (name, contents) in FILES {
        let path = folder.join(name);
        if std::fs::read_to_string(&path).is_ok_and(|current| current == contents) {
            continue;
        }
        let parent = path.parent().unwrap_or(&folder);
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
        std::fs::write(&path, contents)
            .with_context(|| format!("cannot write {}", path.display()))?;
    }
    Ok(folder)
}

/// Adds the plugin in `folder` to the plugin folders that the person set in
/// `current`.
pub fn set(env: &mut Env, folder: &Path, current: Option<OsString>, subagent: &str) {
    let theirs = current.iter().flat_map(std::env::split_paths);
    let folders = theirs
        .filter(|path| path != folder && !path.as_os_str().is_empty())
        .chain([folder.to_path_buf()]);
    // A folder with a `:` in its name cannot be in the list.
    let Some(list) = std::env::join_paths(folders)
        .ok()
        .and_then(|list| list.into_string().ok())
    else {
        return;
    };
    env.set(PLUGINS_VARIABLE, list);
    env.set(SUBAGENT_VARIABLE, subagent);
}

/// The plugin folders that the shell sets.
pub fn from_shell() -> Option<OsString> {
    std::env::var_os(PLUGINS_VARIABLE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_start_keeps_the_files_and_a_changed_file_is_written_again() {
        let dir = tempfile::tempdir().unwrap();
        let folder = write(dir.path()).unwrap();
        let module = folder.join("hooks/register.tsx");
        let written = || std::fs::metadata(&module).unwrap().modified().unwrap();
        let first = written();
        assert_eq!(write(dir.path()).unwrap(), folder);
        assert_eq!(written(), first);

        std::fs::write(&module, "old").unwrap();
        write(dir.path()).unwrap();
        assert_eq!(std::fs::read_to_string(&module).unwrap(), FILES[2].1);
    }

    #[test]
    fn the_header_joins_the_plugin_folders_of_the_person_once() {
        let folder = Path::new("/h/arc-header");
        for (current, expected) in [
            (None, "/h/arc-header"),
            (Some(""), "/h/arc-header"),
            (Some("/mine:/other"), "/mine:/other:/h/arc-header"),
            (Some("/h/arc-header:/mine"), "/mine:/h/arc-header"),
        ] {
            let mut env = Env::default();
            set(
                &mut env,
                folder,
                current.map(OsString::from),
                "architect.auto",
            );
            assert_eq!(env.get(PLUGINS_VARIABLE), Some(expected), "{current:?}");
            assert_eq!(env.get(SUBAGENT_VARIABLE), Some("architect.auto"));
        }
    }
}
