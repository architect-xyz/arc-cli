//! The settings that a project folder can keep in `.arc/config.toml`.
//!
//! The file holds no secret, so a team can commit it. A key, a token and the
//! router address stay in the global file.

use super::Config;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const FOLDER: &str = ".arc";
/// The folder before the rename. A project that has it keeps working.
const LEGACY_FOLDER: &str = ".liquid";
const FILE: &str = "config.toml";

/// Which file `arc` reads and writes for the settings of a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The `.arc` folder of this folder or of the nearest folder above it,
    /// if there is one. Otherwise the global file.
    Auto,
    /// The `.arc` folder, which a write creates in this folder if none exists.
    Local,
    /// The global file only. An `.arc` folder has no effect.
    Global,
}

/// The fields of [`Config`] that a project can set. A missing field takes the
/// global value.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub model: Option<String>,
    pub subagent_model: Option<String>,
    pub auto_mode_model: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_aliases: BTreeMap<String, String>,
    pub cap_usd: Option<f64>,
    pub model_filter: Option<String>,
    pub rank: Option<String>,
    pub effort: Option<String>,
    pub ttft_ms: Option<u32>,
    pub rules: Option<String>,
    pub context_tokens: Option<u64>,
    /// The tool that bare `arc` starts, by id.
    pub tool: Option<String>,
    /// The workspace that this project spends from. Only a project file sets
    /// it: a run in the project acts in this workspace, as `--workspace` does.
    pub workspace: Option<String>,
    /// The project of the exchange that this folder builds. Only a project
    /// file sets it, because a global value would label the spend of every
    /// folder. Each launcher sends its cost tag.
    pub exchange_project: Option<ProjectLink>,
    /// `true` means that a person on this project means to record prompts. It
    /// is not consent: each computer shows the notice and takes a typed `yes`
    /// before it records. Only a project file sets it.
    pub record: Option<bool>,
    pub worktree: Option<WorktreeSettings>,
}

/// The link from a folder to a project of the exchange.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectLink {
    /// The address of the project, as the console shows it.
    pub slug: String,
    /// The cost tag that labels the calls of this folder. It is the slug when
    /// the project uses the default tag.
    pub tag: String,
}

/// What `--worktree` does when the project does not say otherwise.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorktreeSettings {
    /// `true` makes every run of a tool use a worktree. `--no-worktree` turns it off for one run.
    pub enabled: Option<bool>,
    /// The branch or commit that a new worktree starts from. The default is `HEAD`.
    pub base: Option<String>,
    /// Files and folders, relative to the repository, to copy into a new
    /// worktree. They are the ones that git ignores and a build needs, such as `.env`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copy: Vec<String>,
    /// A shell command to run in a new worktree before the tool starts.
    pub setup: Option<String>,
    /// `true` keeps the worktree after a run that changed nothing.
    pub keep: Option<bool>,
}

/// The sign-in fields of [`Config`]. A run in a project that pins a workspace
/// changes them in memory, and a save must not write the change.
#[derive(Debug, Clone, PartialEq)]
pub struct Credentials {
    api_key: Option<String>,
    api_key_workspace: Option<String>,
    workspace_keys: BTreeMap<String, String>,
    cli_token: Option<String>,
    cli_workspace: Option<String>,
    cli_scopes: Vec<crate::api::Scope>,
    cli_expires_at: Option<String>,
    cli_sessions: BTreeMap<String, super::SavedToken>,
}

impl Project {
    /// Copies each setting that `self` lacks from `other`, so the file holds
    /// what a second computer needs. A set field stays. The workspace, the
    /// project link and the record flag are not copied: they name this
    /// project, and a global file has none.
    pub fn fill_from(&mut self, other: &Self) {
        fn fill<T: Clone>(mine: &mut Option<T>, other: &Option<T>) {
            if mine.is_none() {
                mine.clone_from(other);
            }
        }
        fill(&mut self.model, &other.model);
        fill(&mut self.subagent_model, &other.subagent_model);
        fill(&mut self.auto_mode_model, &other.auto_mode_model);
        for (name, model) in &other.model_aliases {
            self.model_aliases
                .entry(name.clone())
                .or_insert_with(|| model.clone());
        }
        fill(&mut self.cap_usd, &other.cap_usd);
        fill(&mut self.model_filter, &other.model_filter);
        fill(&mut self.rank, &other.rank);
        fill(&mut self.effort, &other.effort);
        fill(&mut self.ttft_ms, &other.ttft_ms);
        fill(&mut self.rules, &other.rules);
        fill(&mut self.context_tokens, &other.context_tokens);
        fill(&mut self.tool, &other.tool);
        fill(&mut self.worktree, &other.worktree);
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text)
                .with_context(|| format!("{} is not a valid project config file", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    /// Writes the file through a temporary file, as [`Config::save`] does. The
    /// file is not private, because it holds no secret.
    pub fn save(&self, path: &Path) -> Result<()> {
        super::write_atomic(path, &toml::to_string_pretty(self)?, false)
    }

    /// The fields of `self` that must go in the project file when the merged
    /// value is `self`, the global value is `global` and the file held
    /// `loaded`: a field that differs from the global value, and a field that
    /// the file already held.
    pub fn local_part(&self, global: &Self, loaded: &Self) -> Self {
        fn keep<T: Clone + PartialEq>(
            now: &Option<T>,
            global: &Option<T>,
            was: &Option<T>,
        ) -> Option<T> {
            (now != global || was.is_some())
                .then(|| now.clone())
                .flatten()
        }
        Self {
            model: keep(&self.model, &global.model, &loaded.model),
            subagent_model: keep(
                &self.subagent_model,
                &global.subagent_model,
                &loaded.subagent_model,
            ),
            auto_mode_model: keep(
                &self.auto_mode_model,
                &global.auto_mode_model,
                &loaded.auto_mode_model,
            ),
            model_aliases: self
                .model_aliases
                .iter()
                .filter(|(name, model)| {
                    global.model_aliases.get(*name) != Some(*model)
                        || loaded.model_aliases.contains_key(*name)
                })
                .map(|(name, model)| (name.clone(), model.clone()))
                .collect(),
            cap_usd: keep(&self.cap_usd, &global.cap_usd, &loaded.cap_usd),
            model_filter: keep(
                &self.model_filter,
                &global.model_filter,
                &loaded.model_filter,
            ),
            rank: keep(&self.rank, &global.rank, &loaded.rank),
            effort: keep(&self.effort, &global.effort, &loaded.effort),
            ttft_ms: keep(&self.ttft_ms, &global.ttft_ms, &loaded.ttft_ms),
            rules: keep(&self.rules, &global.rules, &loaded.rules),
            context_tokens: keep(
                &self.context_tokens,
                &global.context_tokens,
                &loaded.context_tokens,
            ),
            tool: keep(&self.tool, &global.tool, &loaded.tool),
            workspace: loaded.workspace.clone(),
            exchange_project: loaded.exchange_project.clone(),
            record: loaded.record,
            worktree: keep(&self.worktree, &global.worktree, &loaded.worktree),
        }
    }
}

impl Config {
    /// The project fields of this config.
    pub fn project(&self) -> Project {
        Project {
            model: self.model.clone(),
            subagent_model: self.subagent_model.clone(),
            auto_mode_model: self.auto_mode_model.clone(),
            model_aliases: self.model_aliases.clone(),
            cap_usd: self.cap_usd,
            model_filter: self.model_filter.clone(),
            rank: self.rank.clone(),
            effort: self.effort.clone(),
            ttft_ms: self.ttft_ms,
            rules: self.rules.clone(),
            context_tokens: self.context_tokens,
            tool: self.tool.clone(),
            workspace: None,
            exchange_project: None,
            record: None,
            worktree: self.worktree.clone(),
        }
    }

    pub fn credentials(&self) -> Credentials {
        Credentials {
            api_key: self.api_key.clone(),
            api_key_workspace: self.api_key_workspace.clone(),
            workspace_keys: self.workspace_keys.clone(),
            cli_token: self.cli_token.clone(),
            cli_workspace: self.cli_workspace.clone(),
            cli_scopes: self.cli_scopes.clone(),
            cli_expires_at: self.cli_expires_at.clone(),
            cli_sessions: self.cli_sessions.clone(),
        }
    }

    pub fn set_credentials(&mut self, from: Credentials) {
        self.api_key = from.api_key;
        self.api_key_workspace = from.api_key_workspace;
        self.workspace_keys = from.workspace_keys;
        self.cli_token = from.cli_token;
        self.cli_workspace = from.cli_workspace;
        self.cli_scopes = from.cli_scopes;
        self.cli_expires_at = from.cli_expires_at;
        self.cli_sessions = from.cli_sessions;
    }

    /// Replaces the project fields. A field that is `None` in `project` is
    /// removed.
    pub fn set_project(&mut self, project: Project) {
        self.model = project.model;
        self.subagent_model = project.subagent_model;
        self.auto_mode_model = project.auto_mode_model;
        self.model_aliases = project.model_aliases;
        self.cap_usd = project.cap_usd;
        self.model_filter = project.model_filter;
        self.rank = project.rank;
        self.effort = project.effort;
        self.ttft_ms = project.ttft_ms;
        self.rules = project.rules;
        self.context_tokens = project.context_tokens;
        self.tool = project.tool;
        self.worktree = project.worktree;
    }

    /// Puts the fields that `project` sets over this config. The aliases
    /// merge, and a project alias wins over a global alias of the same name.
    pub fn overlay(&mut self, project: &Project) {
        fn over<T: Clone>(field: &mut Option<T>, with: &Option<T>) {
            if with.is_some() {
                field.clone_from(with);
            }
        }
        over(&mut self.model, &project.model);
        over(&mut self.subagent_model, &project.subagent_model);
        over(&mut self.auto_mode_model, &project.auto_mode_model);
        self.model_aliases.extend(project.model_aliases.clone());
        over(&mut self.cap_usd, &project.cap_usd);
        over(&mut self.model_filter, &project.model_filter);
        over(&mut self.rank, &project.rank);
        over(&mut self.effort, &project.effort);
        over(&mut self.ttft_ms, &project.ttft_ms);
        over(&mut self.rules, &project.rules);
        over(&mut self.context_tokens, &project.context_tokens);
        over(&mut self.tool, &project.tool);
        over(&mut self.worktree, &project.worktree);
    }
}

/// The project file of `dir`, or of the nearest folder above it that has one.
/// In one folder, `.arc` wins over the `.liquid` folder of an older version.
pub fn find(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().find_map(|folder| {
        [FOLDER, LEGACY_FOLDER]
            .map(|name| folder.join(name).join(FILE))
            .into_iter()
            .find(|path| path.is_file())
    })
}

/// Where a new project file goes: in `dir`.
pub fn new_path(dir: &Path) -> PathBuf {
    dir.join(FOLDER).join(FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aliases(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn the_project_file_gets_only_what_differs_from_the_global_value() {
        let global = Project {
            model: Some("g".into()),
            rank: Some("economy".into()),
            model_aliases: aliases(&[("a", "one")]),
            ..Project::default()
        };
        let loaded = Project {
            effort: Some("high".into()),
            ..Project::default()
        };
        let now = Project {
            model: Some("g".into()),
            rank: Some("fastest".into()),
            effort: Some("high".into()),
            model_aliases: aliases(&[("a", "one"), ("b", "two")]),
            ..Project::default()
        };
        assert_eq!(
            now.local_part(&global, &loaded),
            Project {
                rank: Some("fastest".into()),
                effort: Some("high".into()),
                model_aliases: aliases(&[("b", "two")]),
                ..Project::default()
            }
        );
    }

    #[test]
    fn the_worktree_table_and_tool_overlay_and_a_workspace_stays_in_the_file() {
        let file: Project = toml::from_str(
            "tool = \"omp\"\nworkspace = \"acme\"\n[worktree]\nenabled = true\ncopy = [\".env\"]\nsetup = \"npm ci\"\n",
        )
        .unwrap();
        let mut config = Config::default();
        config.overlay(&file);
        assert_eq!(config.tool.as_deref(), Some("omp"));
        let worktree = config.worktree.clone().unwrap();
        assert_eq!(worktree.copy, [".env"]);
        assert_eq!(worktree.setup.as_deref(), Some("npm ci"));
        assert_eq!(config.project().workspace, None);
        let local = config.project().local_part(&Project::default(), &file);
        assert_eq!(local, file, "a save keeps the pinned workspace");
        assert!(toml::from_str::<Project>("[worktree]\nrun = \"x\"").is_err());
    }
}
