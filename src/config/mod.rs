//! The saved settings and the rules that combine them with the environment.

use crate::announcement::Announcement;
use crate::api::{Scope, derive_account_url, derive_app_url, normalize_origin};
use crate::models::filter;
use crate::models::name;
use anyhow::{Context, Result, bail};
pub use project::{Choice, Project};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub mod project;

/// The production router. The origin has no `/v1`: Claude Code adds it, and
/// the harnesses that want it get it from the plan.
pub const DEFAULT_BASE_URL: &str = "https://router.inference.ai.exchange";
pub const DEFAULT_MODEL: &str = "architect.auto";

/// The API key that one project spends with. A run in a folder that is linked
/// to the project uses it in place of the active key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectKey {
    /// The workspace that the key spends from.
    pub workspace: String,
    pub key: String,
}

/// What `arc` keeps between runs. The file holds secrets, so it is
/// readable by its owner only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Config {
    /// The router, where a coding agent sends its requests.
    pub base_url: Option<String>,
    /// An API key. A coding agent spends with it.
    pub api_key: Option<String>,
    /// The workspace that `api_key` spends from. `None` means unknown, and a
    /// launch then asks the exchange.
    pub api_key_workspace: Option<String>,
    /// The saved keys of the other workspaces, with one entry for each
    /// workspace that this machine signed in to. A sign-in to one of these
    /// workspaces makes its key the active key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub workspace_keys: BTreeMap<String, String>,
    /// The key of each project that `arc project init` made one for, by the
    /// address of the project. The key stays in this file and never goes in the
    /// project file, which a team commits.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_keys: BTreeMap<String, ProjectKey>,
    /// The model that a coding agent starts with when `--model` is not given.
    pub model: Option<String>,
    /// The model for the subagents and background calls of Claude Code and
    /// OpenCode. Absent means Auto for Claude Code and `model` for OpenCode.
    pub subagent_model: Option<String>,
    /// The model for the classifier of Claude Code's auto mode, which checks
    /// an action before it runs. Absent means that Claude Code chooses, which
    /// under `arc claude` is the subagent model.
    pub auto_mode_model: Option<String>,
    /// Short names that a person saved with `arc model alias`, each with the
    /// model id it stands for. A name never matches a built-in alias.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_aliases: BTreeMap<String, String>,
    /// The most one request may cost, in USD, sent as `x-architect-cap-usd`.
    pub cap_usd: Option<f64>,
    /// Filters on the model list that a coding agent reads, as a query string
    /// such as `cost_tier=low&provider=acme`. Checked when it is saved.
    pub model_filter: Option<String>,
    /// How a router model ranks offers: `smartest`, `fastest`, `cheapest`,
    /// `premium`, `balanced` or `economy`. Added to a router model's name
    /// that has no ranking of its own.
    pub rank: Option<String>,
    /// How hard the model thinks: `low`, `medium` or `high`.
    pub effort: Option<String>,
    /// The slowest first token that a request accepts, in milliseconds.
    pub ttft_ms: Option<u32>,
    /// Purchasing rules as compact JSON, the `exchange` block of a request,
    /// sent as `x-architect-rules`. Checked when it is saved.
    pub rules: Option<String>,
    /// The input window to tell a tool, in tokens. Absent means the window
    /// that the exchange states for the model.
    pub context_tokens: Option<u64>,
    /// The account gateway, when it cannot be derived from `base_url`.
    pub account_url: Option<String>,
    /// The web application, when it cannot be derived from `base_url`.
    pub app_url: Option<String>,
    /// The token that `arc login` got. It manages the workspace
    /// and cannot place jobs. It is not an API key.
    pub cli_token: Option<String>,
    /// The workspace the token acts in.
    pub cli_workspace: Option<String>,
    /// What the token may do.
    #[serde(default)]
    pub cli_scopes: Vec<Scope>,
    /// When the token ends, RFC 3339. Absent for a token saved before this
    /// field existed.
    pub cli_expires_at: Option<String>,
    /// The tokens of the other workspaces, with one entry for each workspace
    /// that this machine signed in to. `arc workspace use` makes one of
    /// them the active token, as it does for a key in `workspace_keys`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cli_sessions: BTreeMap<String, SavedToken>,
    /// The sign-in of `arc login --provider`. It is apart from the fields
    /// above, so that neither sign-in replaces the other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_session: Option<ProviderSession>,
    /// How to show each known workspace, by handle. A sign-in fills it. A
    /// workspace with no entry shows its handle.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub workspace_labels: BTreeMap<String, WorkspaceLabel>,
    /// A random id for this machine, made on first use. It names no person.
    pub install_id: Option<Uuid>,
    /// `false` turns the usage events off. Absent means on.
    pub telemetry: Option<bool>,
    /// `false` gives a coding agent the saved key itself. Absent means that a
    /// run asks the exchange for a session key, and gives the agent that.
    pub session_key: Option<bool>,
    /// `tui` or `classic`: how `arc` with no command draws its menu.
    /// Absent means the full-screen interface when the terminal is large enough.
    pub ui: Option<String>,
    /// What `arc claude` shares with a plain `claude`. Absent means that
    /// `arc claude` asks at its next start at a terminal.
    pub claude_share: Option<Vec<Share>>,
    /// The last coding-agent session, so the menu can offer to resume it.
    pub last_session: Option<LastSession>,
    /// The last check for a newer version of `arc`.
    pub update_check: Option<UpdateCheck>,
    /// The tool that bare `arc` starts, by id.
    pub tool: Option<String>,
    /// What `--worktree` does when no flag says otherwise.
    pub worktree: Option<project::WorktreeSettings>,
    /// The project files whose setup command the person allowed, by path. The
    /// value is the SHA-256 of the file, so a change asks again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub trusted_projects: BTreeMap<String, String>,
}

/// The token of a workspace that is not the active one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedToken {
    pub token: String,
    #[serde(default)]
    pub scopes: Vec<Scope>,
    pub expires_at: Option<String>,
}

/// A sign-in that answers reservations for the providers of one workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSession {
    /// The workspace that owns the providers.
    pub workspace: String,
    #[serde(flatten)]
    pub token: SavedToken,
}

/// A workspace as a person knows it: its name, under the organization that
/// pays for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLabel {
    pub name: String,
    /// The name of the organization above the workspace, or `Personal` for
    /// a workspace of one person. Absent for an organization itself.
    pub organization: Option<String>,
}

impl WorkspaceLabel {
    pub const PERSONAL: &'static str = "Personal";

    /// `Organization › Workspace`.
    pub fn display(&self) -> String {
        match &self.organization {
            Some(organization) => format!("{organization} › {}", self.name),
            None => self.name.clone(),
        }
    }
}

impl From<crate::api::WorkspaceName> for WorkspaceLabel {
    fn from(w: crate::api::WorkspaceName) -> Self {
        let organization = match w.parent_name {
            Some(parent) => Some(parent),
            None if w.is_organization => None,
            None => Some(Self::PERSONAL.to_string()),
        };
        Self {
            name: w.name,
            organization,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateCheck {
    /// Unix seconds.
    pub at: u64,
    /// The newest version found. A failed check keeps the previous value.
    pub latest: Option<String>,
    /// The announcement that the same check found.
    #[serde(default)]
    pub announcement: Option<Announcement>,
}

/// One of the three saved models.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ModelSlot {
    /// The main agent of each tool.
    #[default]
    Primary,
    /// The subagents and background calls of Claude Code and OpenCode.
    Subagent,
    /// The classifier of Claude Code's auto mode.
    AutoMode,
}

impl ModelSlot {
    pub const ALL: [Self; 3] = [Self::Primary, Self::Subagent, Self::AutoMode];

    /// The name of the setting in `arc config`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Primary => "model",
            Self::Subagent => "subagent-model",
            Self::AutoMode => "auto-mode-model",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|slot| slot.key() == key)
    }

    /// The name of the setting at the start of a line.
    pub fn label(self) -> &'static str {
        match self {
            Self::Primary => "Primary model",
            Self::Subagent => "Subagent model",
            Self::AutoMode => "Auto mode model",
        }
    }

    /// The name of the setting in a sentence.
    pub fn noun(self) -> &'static str {
        match self {
            Self::Primary => "primary model",
            Self::Subagent => "subagent model",
            Self::AutoMode => "auto mode model",
        }
    }

    pub fn field(self, config: &mut Config) -> &mut Option<String> {
        match self {
            Self::Primary => &mut config.model,
            Self::Subagent => &mut config.subagent_model,
            Self::AutoMode => &mut config.auto_mode_model,
        }
    }
}

/// A part of the Claude Code setup of a plain `claude` that `arc claude`
/// also uses. See [`crate::claude_home`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Share {
    /// `CLAUDE.md`, skills, agents, commands and output styles.
    Instructions,
    /// The installed plugins and their marketplaces.
    Plugins,
    /// The settings file: hooks, permissions and effort.
    Settings,
}

impl Share {
    pub const ALL: [Share; 3] = [Self::Instructions, Self::Plugins, Self::Settings];

    pub fn name(self) -> &'static str {
        match self {
            Self::Instructions => "instructions",
            Self::Plugins => "plugins",
            Self::Settings => "settings",
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            Self::Instructions => "CLAUDE.md, skills, agents, commands and output styles",
            Self::Plugins => "installed plugins",
            Self::Settings => "hooks, permissions and effort from settings.json",
        }
    }

    /// A comma list such as `instructions,plugins`. `none` is the empty list.
    pub fn parse_list(text: &str) -> Result<Vec<Self>> {
        if text.trim() == "none" {
            return Ok(vec![]);
        }
        let mut picked = vec![];
        for word in text.split(',').map(str::trim).filter(|w| !w.is_empty()) {
            let Some(share) = Self::ALL.into_iter().find(|s| s.name() == word) else {
                let names: Vec<_> = Self::ALL.iter().map(|s| s.name()).collect();
                bail!(
                    "`{word}` is not a part to share; choose from {}, or none",
                    names.join(", ")
                );
            };
            picked.push(share);
        }
        Ok(Self::ALL
            .into_iter()
            .filter(|s| picked.contains(s))
            .collect())
    }

    /// The list as `parse_list` reads it, in the order of [`Self::ALL`].
    pub fn list(shares: &[Self]) -> String {
        if shares.is_empty() {
            return "none".to_string();
        }
        shares
            .iter()
            .map(|s| s.name())
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// What `arc` remembers about the last coding-agent session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LastSession {
    /// The id of the tool in the connect guide.
    pub tool: String,
    pub model: String,
    pub cap_usd: Option<f64>,
    /// Unix seconds when the tool started.
    pub at: u64,
    /// Requests the exchange settled for the session, when it could be read.
    pub requests: Option<u64>,
    pub charged_usd: Option<f64>,
}

impl Config {
    /// Makes `key` the active key. `workspace` is the workspace that it spends
    /// from, if known. If the replaced key spends from another known
    /// workspace, it goes into `workspace_keys`.
    pub fn use_key(&mut self, key: String, workspace: Option<String>) {
        if let (Some(old), Some(old_workspace)) =
            (self.api_key.take(), self.api_key_workspace.take())
            && workspace.as_ref() != Some(&old_workspace)
        {
            self.workspace_keys.insert(old_workspace, old);
        }
        if let Some(workspace) = &workspace {
            self.workspace_keys.remove(workspace);
        }
        self.api_key = Some(key);
        self.api_key_workspace = workspace;
    }

    /// Makes the saved key of `workspace` the active key, after a sign-in to
    /// it. `active_in` is the workspace of the active key, or `None` if it is
    /// unknown. A key of unknown workspace stays active. Returns whether a key
    /// is active.
    pub fn switch_workspace(&mut self, workspace: &str, active_in: Option<String>) -> bool {
        self.api_key_workspace = active_in;
        let keep = self.api_key.is_some()
            && self
                .api_key_workspace
                .as_deref()
                .is_none_or(|active| active == workspace);
        if !keep {
            if let (Some(key), Some(other)) = (self.api_key.take(), self.api_key_workspace.take()) {
                self.workspace_keys.insert(other, key);
            }
            self.api_key = self.workspace_keys.remove(workspace);
            self.api_key_workspace = self.api_key.as_ref().map(|_| workspace.to_string());
        }
        self.api_key.is_some()
    }

    /// Makes `token` the active token of `workspace`. The token that was
    /// active for another workspace is kept for `switch_to`.
    pub fn sign_in(&mut self, workspace: &str, token: SavedToken) {
        self.stash_token();
        self.cli_sessions.remove(workspace);
        self.cli_token = Some(token.token);
        self.cli_scopes = token.scopes;
        self.cli_expires_at = token.expires_at;
        self.cli_workspace = Some(workspace.to_string());
    }

    fn stash_token(&mut self) {
        if let (Some(token), Some(workspace)) = (self.cli_token.take(), self.cli_workspace.take()) {
            self.cli_sessions.insert(
                workspace,
                SavedToken {
                    token,
                    scopes: std::mem::take(&mut self.cli_scopes),
                    expires_at: self.cli_expires_at.take(),
                },
            );
        }
    }

    /// The workspace that a command acts in: the one of the sign-in, else the
    /// one of the saved key.
    pub fn active_workspace(&self) -> Option<&str> {
        let signed_in = self.cli_token.as_ref().and(self.cli_workspace.as_deref());
        signed_in.or(self.api_key_workspace.as_deref())
    }

    /// Every workspace with a saved token or key, by handle.
    pub fn known_workspaces(&self) -> Vec<String> {
        let mut all: Vec<String> = self
            .cli_sessions
            .keys()
            .chain(self.workspace_keys.keys())
            .cloned()
            .chain(self.cli_token.as_ref().and(self.cli_workspace.clone()))
            .chain(self.api_key.as_ref().and(self.api_key_workspace.clone()))
            .collect();
        all.sort();
        all.dedup();
        all
    }

    /// Resolves what a person typed to a known workspace. The typed text is a
    /// handle, or the name of the workspace as `list` shows it, in any case,
    /// or a part of either that no other workspace contains.
    pub fn find_workspace(&self, typed: &str) -> Result<String> {
        self.find_among(self.known_workspaces(), typed)
    }

    /// As [`Self::find_workspace`], and also finds the workspace of the
    /// provider sign-in.
    pub fn find_signed_in(&self, typed: &str) -> Result<String> {
        let mut known = self.known_workspaces();
        if let Some(provider) = &self.provider_session
            && !known.contains(&provider.workspace)
        {
            known.push(provider.workspace.clone());
        }
        self.find_among(known, typed)
    }

    fn find_among(&self, known: Vec<String>, typed: &str) -> Result<String> {
        let want = typed.trim().to_lowercase();
        if let Some(exact) = known.iter().find(|w| w.to_lowercase() == want) {
            return Ok(exact.clone());
        }
        let shown = |w: &String| self.workspace_display(w).to_lowercase();
        if let Some(exact) = known.iter().find(|w| shown(w) == want) {
            return Ok(exact.clone());
        }
        let near: Vec<&String> = known
            .iter()
            .filter(|w| w.to_lowercase().contains(&want) || shown(w).contains(&want))
            .collect();
        match near.as_slice() {
            [one] => Ok((*one).clone()),
            [] => bail!(
                "no saved workspace matches `{typed}`: run `arc workspace list`, or `arc login` to add one"
            ),
            many => bail!(
                "`{typed}` matches {}; type more of the name",
                many.iter()
                    .map(|w| w.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    /// `Organization › Workspace` for a known workspace, else its handle.
    pub fn workspace_display(&self, workspace: &str) -> String {
        self.workspace_labels
            .get(workspace)
            .map_or_else(|| workspace.to_string(), WorkspaceLabel::display)
    }

    /// Makes `workspace` the active workspace: its token and its key. The
    /// ones that were active are kept. `workspace` must be one of
    /// [`Self::known_workspaces`].
    pub fn switch_to(&mut self, workspace: &str) -> Result<()> {
        if !self.known_workspaces().iter().any(|w| w == workspace) {
            bail!("not signed in to {workspace}: run `arc login`");
        }
        if self.cli_workspace.as_deref() != Some(workspace) || self.cli_token.is_none() {
            self.stash_token();
            if let Some(saved) = self.cli_sessions.remove(workspace) {
                self.cli_token = Some(saved.token);
                self.cli_scopes = saved.scopes;
                self.cli_expires_at = saved.expires_at;
                self.cli_workspace = Some(workspace.to_string());
            }
        }
        self.switch_workspace(workspace, self.api_key_workspace.clone());
        Ok(())
    }

    /// Forgets the tokens and the key of `workspace`.
    pub fn sign_out(&mut self, workspace: &str) {
        self.provider_session
            .take_if(|provider| provider.workspace == workspace);
        self.cli_sessions.remove(workspace);
        self.workspace_keys.remove(workspace);
        self.project_keys
            .retain(|_, saved| saved.workspace != workspace);
        self.workspace_labels.remove(workspace);
        if self.cli_workspace.as_deref() == Some(workspace) {
            self.cli_token = None;
            self.cli_workspace = None;
            self.cli_scopes.clear();
            self.cli_expires_at = None;
        }
        if self.api_key_workspace.as_deref() == Some(workspace) {
            self.api_key = None;
            self.api_key_workspace = None;
        }
    }

    /// `INFERENCE_CLI_CONFIG`, else `$XDG_CONFIG_HOME/arc/config.toml`, else
    /// `~/.config/arc/config.toml`. A file at the old `liquid` folder is copied
    /// there once, and the old file stays. `INFERENCE_CONFIG` still works for now, but
    /// the server programs read the same name as their own `inference.toml`, and
    /// `arc` saves to its file, so it says so.
    pub fn path(env: &impl Fn(&str) -> Option<String>) -> Result<PathBuf> {
        if let Some(path) = env("INFERENCE_CLI_CONFIG") {
            return Ok(PathBuf::from(path));
        }
        if let Some(path) = env("INFERENCE_CONFIG") {
            eprintln!(
                "note: `arc` reads INFERENCE_CONFIG as its own config file, and saves to it. The server programs use that name for inference.toml. Use INFERENCE_CLI_CONFIG={path} instead."
            );
            return Ok(PathBuf::from(path));
        }
        let dir = match (env("XDG_CONFIG_HOME"), env("HOME")) {
            (Some(xdg), _) if !xdg.is_empty() => PathBuf::from(xdg),
            (_, Some(home)) => PathBuf::from(home).join(".config"),
            _ => bail!("cannot find a config directory: set HOME or INFERENCE_CLI_CONFIG"),
        };
        let path = dir.join("arc").join("config.toml");
        copy_legacy(&dir.join("liquid").join("config.toml"), &path);
        Ok(path)
    }

    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text)
                .with_context(|| format!("{} is not a valid config file", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    /// Writes the file through a temporary file, so a crash never leaves half
    /// a file. The temporary file is private before it holds a secret.
    pub fn save(&self, path: &Path) -> Result<()> {
        write_atomic(path, &toml::to_string_pretty(self)?, true)
    }
}

/// Copies the config file of the version before the rename to `new`, when `new`
/// does not exist. The old file stays, so an older `liquid` keeps its settings.
/// A failure only means that the person signs in again.
fn copy_legacy(old: &Path, new: &Path) {
    if new.exists() {
        return;
    }
    let Ok(text) = fs::read_to_string(old) else {
        return;
    };
    if write_atomic(new, &text, true).is_ok() {
        eprintln!(
            "note: `arc` copied its settings from {} to {}.",
            old.display(),
            new.display()
        );
    }
}

/// Writes through a temporary file, so a crash never leaves half a file. A
/// private file is private before it holds its text.
pub(crate) fn write_atomic(path: &Path, text: &str, private: bool) -> Result<()> {
    let dir = path.parent().context("config path has no directory")?;
    fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let tmp = path.with_extension("toml.tmp");
    if private {
        write_private(&tmp, text)?;
    } else {
        fs::write(&tmp, text).with_context(|| format!("cannot write {}", tmp.display()))?;
    }
    fs::rename(&tmp, path).with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(unix)]
pub(crate) fn write_private(path: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("cannot write {}", path.display()))?;
    file.write_all(text.as_bytes())?;
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn write_private(path: &Path, text: &str) -> Result<()> {
    fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))
}

/// The saved config with the environment applied on top.
#[derive(Debug, Clone)]
pub struct Settings {
    pub config: Config,
    pub path: PathBuf,
    pub base_url: String,
    pub account_url: Option<String>,
    pub app_url: Option<String>,
    pub api_key: Option<String>,
    pub key_from_env: bool,
    /// The workspace of the project key in use, when a folder's project has one.
    project_key_workspace: Option<String>,
    /// `--workspace` or `INFERENCE_WORKSPACE` made `config` act in another
    /// workspace for this run. The file keeps the workspace that was active.
    pub switched: bool,
    /// The project file, when the project fields of `config` come from it.
    pub layer: Option<Layer>,
    /// The file that the last `save` wrote the project fields to.
    last_saved: std::sync::Arc<std::sync::Mutex<Option<PathBuf>>>,
}

/// A project file laid over the global file. `Settings::save` splits `config`
/// again: the project fields go to the project file and the rest to the global
/// file.
#[derive(Debug, Clone)]
pub struct Layer {
    pub path: PathBuf,
    /// The project fields of the global file.
    global: Project,
    /// The project fields that the project file held when it was read.
    loaded: Project,
    /// What the last save wrote to the project file.
    written: std::sync::Arc<std::sync::Mutex<Option<Project>>>,
    /// Set when the project pins a workspace.
    pin: Option<Pin>,
}

impl Layer {
    /// What the project file holds now: the last write, else what was read.
    pub fn current(&self) -> Project {
        self.written
            .lock()
            .ok()
            .and_then(|written| written.clone())
            .unwrap_or_else(|| self.loaded.clone())
    }
}

/// The sign-in of the global file before a project pinned a workspace, and the
/// sign-in after.
#[derive(Debug, Clone)]
struct Pin {
    before: project::Credentials,
    after: project::Credentials,
}

impl Settings {
    /// Reads the global file, and lays the project file over it as `choice`
    /// says. `dir` is the current folder.
    pub fn load(choice: Choice, dir: &Path) -> Result<Self> {
        let env = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        let path = Config::path(&env)?;
        let config = Config::load(&path)?;
        let mut settings = Self::resolve(config, path, env);
        let project_path = match choice {
            Choice::Global => None,
            Choice::Auto => project::find(dir),
            Choice::Local => Some(project::find(dir).unwrap_or_else(|| project::new_path(dir))),
        };
        if let Some(project_path) = project_path {
            settings.use_project(project_path)?;
        }
        Ok(settings)
    }

    /// Lays the project file at `path` over the global settings. A file that
    /// does not exist yet holds nothing.
    pub fn use_project(&mut self, path: PathBuf) -> Result<()> {
        let loaded = Project::load(&path)?;
        let global = self.config.project();
        self.config.overlay(&loaded);
        self.layer = Some(Layer {
            path,
            global,
            loaded,
            written: Default::default(),
            pin: None,
        });
        Ok(())
    }

    /// Which settings are in use: the project file over the global file, or
    /// the global file alone.
    pub fn scope_label(&self) -> &'static str {
        if self.layer.is_some() {
            "project over global"
        } else {
            "global"
        }
    }

    /// Chooses the workspace and the key of this run, in the one order that
    /// works. `--workspace` (`flag`) wins and marks the run as switched.
    /// Without it, a project file that pins a workspace must pass `trust`
    /// first, then the pin applies, then the key that the project saved.
    /// `project_applies` is false for a command that reads the project file
    /// to decide on trust, so the file has no effect on it.
    pub fn select_workspace(
        &mut self,
        flag: Option<&str>,
        project_applies: bool,
        trust: impl FnOnce(&Self) -> Result<()>,
    ) -> Result<()> {
        match flag {
            Some(workspace) => self.use_workspace(workspace),
            None if !project_applies => Ok(()),
            None => {
                if self.pinned_workspace().is_some() {
                    trust(self)?;
                }
                self.pin_workspace()?;
                self.use_project_key();
                Ok(())
            }
        }
    }

    /// The workspace that the project file pins, as written in the file.
    pub fn pinned_workspace(&self) -> Option<&str> {
        self.layer.as_ref()?.loaded.workspace.as_deref()
    }

    /// Acts in the workspace that the project file pins, if it pins one. Run
    /// it only when `--workspace` is not given.
    pub fn pin_workspace(&mut self) -> Result<()> {
        let Some(typed) = self.layer.as_ref().and_then(|l| l.loaded.workspace.clone()) else {
            return Ok(());
        };
        let before = self.config.credentials();
        let workspace = self.config.find_workspace(&typed).with_context(|| {
            format!("the project pins the workspace `{typed}`; sign in to it with `arc login`")
        })?;
        self.config.switch_to(&workspace)?;
        if !self.key_from_env {
            self.api_key = self.config.api_key.clone();
        }
        let after = self.config.credentials();
        if let Some(layer) = &mut self.layer {
            layer.pin = Some(Pin { before, after });
        }
        Ok(())
    }

    /// `ARCHITECT_API_KEY`, `ARCHITECT_BASE_URL`, `INFERENCE_ACCOUNT_URL` and
    /// `INFERENCE_APP_URL` win over the file, so a CI job or a one-off shell can
    /// override a saved login. The account gateway and the application follow
    /// the router's name (`router.<domain>`) unless they are set.
    pub fn resolve(config: Config, path: PathBuf, env: impl Fn(&str) -> Option<String>) -> Self {
        let env_key = env("ARCHITECT_API_KEY");
        let key_from_env = env_key.is_some();
        let base_url = env("ARCHITECT_BASE_URL")
            .or_else(|| config.base_url.clone())
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
        let base_url = normalize_origin(&base_url).unwrap_or(base_url);
        let api_key = env_key.or_else(|| config.api_key.clone());
        let account_url = env("INFERENCE_ACCOUNT_URL")
            .or_else(|| config.account_url.clone())
            .or_else(|| derive_account_url(&base_url));
        let app_url = env("INFERENCE_APP_URL")
            .or_else(|| config.app_url.clone())
            .or_else(|| derive_app_url(&base_url));
        Self {
            config,
            path,
            base_url,
            account_url,
            app_url,
            api_key,
            key_from_env,
            project_key_workspace: None,
            switched: false,
            layer: None,
            last_saved: Default::default(),
        }
    }

    /// Acts in `typed` for this run only. A command that writes the settings
    /// then refuses, because the write would keep the switch.
    pub fn use_workspace(&mut self, typed: &str) -> Result<()> {
        let workspace = self.config.find_workspace(typed)?;
        self.config.switch_to(&workspace)?;
        if !self.key_from_env {
            self.api_key = self.config.api_key.clone();
        }
        self.switched = true;
        Ok(())
    }

    /// This run acts in another workspace because of `--workspace`.
    pub fn switched(&self) -> bool {
        self.switched
    }

    /// `Organization › Workspace` of the active workspace, when one is known.
    pub fn workspace_display(&self) -> Option<String> {
        let workspace = self.config.active_workspace()?;
        Some(self.config.workspace_display(workspace))
    }

    pub fn model(&self) -> &str {
        self.config.model.as_deref().unwrap_or(DEFAULT_MODEL)
    }

    /// The saved model of `slot`. The primary model has a default. The other
    /// two are `None` when they are not set, and each tool then chooses.
    pub fn model_of(&self, slot: ModelSlot) -> Option<&str> {
        match slot {
            ModelSlot::Primary => Some(self.model()),
            ModelSlot::Subagent => self.config.subagent_model.as_deref(),
            ModelSlot::AutoMode => self.config.auto_mode_model.as_deref(),
        }
    }

    /// The name a tool sends: the typed or saved model, with the saved
    /// ranking added when the name is a router model with none.
    pub fn model_for_run(&self, typed: Option<&str>) -> String {
        let name = name::normalize(typed.unwrap_or(self.model()));
        match self.config.rank.as_deref() {
            Some(rank) if name.starts_with("architect.") && !name.contains(':') => {
                format!("{name}:{rank}")
            }
            _ => name,
        }
    }

    /// The filters for this run: the ones typed, else the saved ones.
    pub fn model_filter(&self, typed: Option<&[String]>) -> Result<Option<String>> {
        match typed {
            Some(parts) => filter::normalize(parts),
            None => Ok(self.config.model_filter.clone()),
        }
    }

    /// The workspace of the sign-in, when there is one.
    pub fn signed_in_workspace(&self) -> Option<&str> {
        self.config.cli_token.as_ref()?;
        self.config.cli_workspace.as_deref()
    }

    /// Uses the key that `arc project init` saved for the project of this
    /// folder, if there is one. `ARCHITECT_API_KEY` still wins.
    pub fn use_project_key(&mut self) {
        if self.key_from_env {
            return;
        }
        let Some(slug) = self
            .layer
            .as_ref()
            .and_then(|layer| layer.current().exchange_project)
            .map(|link| link.slug)
        else {
            return;
        };
        if let Some(saved) = self.config.project_keys.get(&slug) {
            self.api_key = Some(saved.key.clone());
            self.project_key_workspace = Some(saved.workspace.clone());
        }
    }

    /// The recorded workspace of the key in use. A key from `ARCHITECT_API_KEY`
    /// has none, because the file records only the saved key.
    pub fn key_workspace(&self) -> Option<&str> {
        if self.key_from_env {
            return None;
        }
        if let Some(workspace) = &self.project_key_workspace {
            return Some(workspace);
        }
        self.config.api_key_workspace.as_deref()
    }

    pub fn require_key(&self) -> Result<&str> {
        self.api_key
            .as_deref()
            .context("no API key: run `arc login`, `arc login --key`, or set ARCHITECT_API_KEY")
    }

    pub fn save(&self) -> Result<()> {
        if self.switched {
            bail!(
                "this run acts in another workspace for one command; run `arc workspace use` to change the saved settings"
            );
        }
        let Some(layer) = &self.layer else {
            return self.config.save(&self.path);
        };
        let base = layer.current();
        let local = self.config.project().local_part(&layer.global, &base);
        let mut global = self.config.clone();
        if let Some(pin) = &layer.pin {
            if global.credentials() != pin.after {
                bail!(
                    "this project pins a workspace, so a command that changes the sign-in would save the wrong one; run it with `--global`"
                );
            }
            global.set_credentials(pin.before.clone());
        }
        global.set_project(layer.global.clone());
        global.save(&self.path)?;
        let wrote = local != base;
        if wrote {
            local.save(&layer.path)?;
            if let Ok(mut written) = layer.written.lock() {
                *written = Some(local);
            }
        }
        let target = if wrote { &layer.path } else { &self.path };
        if let Ok(mut last) = self.last_saved.lock() {
            *last = Some(target.clone());
        }
        Ok(())
    }

    /// Says which file the last save wrote, when a project file makes that
    /// unclear. Without one, every save goes to the global file.
    pub fn print_saved(&self) {
        if self.layer.is_none() {
            return;
        }
        let last = self.last_saved.lock().ok().and_then(|last| last.clone());
        if let Some(path) = last.as_ref() {
            let kind = if *path == self.path {
                "global"
            } else {
                "project"
            };
            println!("  saved to the {kind} file {}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::env;

    #[test]
    fn the_path_prefers_arc_config_then_xdg_then_home() {
        let path = |pairs| Config::path(&env(pairs)).unwrap();
        assert_eq!(
            path(&[("INFERENCE_CLI_CONFIG", "/a.toml"), ("HOME", "/h")]),
            PathBuf::from("/a.toml")
        );
        assert_eq!(
            path(&[
                ("INFERENCE_CLI_CONFIG", "/a.toml"),
                ("INFERENCE_CONFIG", "/server/inference.toml")
            ]),
            PathBuf::from("/a.toml"),
            "the new name wins over the old one"
        );
        assert_eq!(
            path(&[("INFERENCE_CONFIG", "/old.toml"), ("HOME", "/h")]),
            PathBuf::from("/old.toml"),
            "the old name still works"
        );
        assert_eq!(
            path(&[("XDG_CONFIG_HOME", "/x"), ("HOME", "/h")]),
            PathBuf::from("/x/arc/config.toml")
        );
        assert_eq!(
            path(&[("HOME", "/h")]),
            PathBuf::from("/h/.config/arc/config.toml")
        );
        assert!(Config::path(&env(&[])).is_err());
    }

    #[test]
    fn a_legacy_file_is_copied_once_and_stays() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("liquid").join("config.toml");
        let new = dir.path().join("arc").join("config.toml");
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, "api_key = \"k\"\n").unwrap();
        copy_legacy(&old, &new);
        assert_eq!(fs::read_to_string(&new).unwrap(), "api_key = \"k\"\n");
        fs::write(&new, "api_key = \"newer\"\n").unwrap();
        copy_legacy(&old, &new);
        assert_eq!(fs::read_to_string(&new).unwrap(), "api_key = \"newer\"\n");
        assert!(old.exists());
    }

    #[test]
    fn a_saved_ranking_applies_only_to_a_router_model_without_one() {
        let config = Config {
            rank: Some("economy".into()),
            ..Config::default()
        };
        let s = Settings::resolve(config, "c".into(), env(&[]));
        assert_eq!(s.model_for_run(None), "architect.auto:economy");
        assert_eq!(
            s.model_for_run(Some("architect/auto")),
            "architect.auto:economy"
        );
        assert_eq!(
            s.model_for_run(Some("architect.auto:fastest")),
            "architect.auto:fastest"
        );
        assert_eq!(s.model_for_run(Some("gpt-oss-120b")), "gpt-oss-120b");
    }

    fn key(key: &str, workspace: Option<&str>) -> Config {
        Config {
            api_key: Some(key.into()),
            api_key_workspace: workspace.map(str::to_string),
            ..Config::default()
        }
    }

    #[test]
    fn a_key_from_the_environment_has_no_workspace() {
        let config = Config {
            cli_token: Some("lqc_t".into()),
            cli_workspace: Some("a".into()),
            ..key("sk-liquid-a", Some("a"))
        };
        let saved = Settings::resolve(config.clone(), "c".into(), env(&[]));
        assert_eq!(saved.key_workspace(), Some("a"));
        let from_env = Settings::resolve(
            config,
            "c".into(),
            env(&[("ARCHITECT_API_KEY", "sk-liquid-x")]),
        );
        assert_eq!(from_env.key_workspace(), None);
    }

    fn token(text: &str) -> SavedToken {
        SavedToken {
            token: text.into(),
            scopes: vec![Scope::Read],
            expires_at: Some("2099-01-01T00:00:00Z".into()),
        }
    }

    /// Signed in to `acme` and `home`, with a key for each. `home` is active.
    fn two_workspaces() -> Config {
        let mut config = Config::default();
        config.sign_in("acme", token("lqc_acme"));
        config.use_key("sk-liquid-acme".into(), Some("acme".into()));
        config.sign_in("home", token("lqc_home"));
        config.use_key("sk-liquid-home".into(), Some("home".into()));
        config
    }

    #[test]
    fn a_second_sign_in_keeps_the_first_for_a_later_switch() {
        let mut config = two_workspaces();
        assert_eq!(config.cli_workspace.as_deref(), Some("home"));
        assert_eq!(config.cli_sessions["acme"].token, "lqc_acme");
        assert_eq!(config.known_workspaces(), vec!["acme", "home"]);

        config.switch_to("acme").unwrap();
        assert_eq!(config.cli_token.as_deref(), Some("lqc_acme"));
        assert_eq!(config.api_key.as_deref(), Some("sk-liquid-acme"));
        assert_eq!(config.api_key_workspace.as_deref(), Some("acme"));
        assert_eq!(config.cli_sessions["home"].token, "lqc_home");
        assert_eq!(config.workspace_keys["home"], "sk-liquid-home");
        assert!(!config.cli_sessions.contains_key("acme"));

        config.switch_to("home").unwrap();
        assert_eq!(config, {
            let mut back = two_workspaces();
            back.switch_to("home").unwrap();
            back
        });
        assert_eq!(config.active_workspace(), Some("home"));
    }

    #[test]
    fn a_typed_name_finds_one_workspace_or_says_why_not() {
        let mut config = two_workspaces();
        config.workspace_labels.insert(
            "acme".into(),
            WorkspaceLabel {
                name: "Backend".into(),
                organization: Some("Acme Inc".into()),
            },
        );
        assert_eq!(config.find_workspace("ACME").unwrap(), "acme");
        assert_eq!(config.find_workspace("acme inc › backend").unwrap(), "acme");
        assert_eq!(config.find_workspace("back").unwrap(), "acme");
        assert!(config.find_workspace("zzz").is_err());
        config.sign_in("acme-two", token("lqc_two"));
        let e = config.find_workspace("acme-").unwrap().to_string();
        assert_eq!(e, "acme-two");
        let e = config.find_workspace("ac").unwrap_err().to_string();
        assert!(e.contains("acme") && e.contains("acme-two"), "{e}");
    }

    fn provider(workspace: &str) -> ProviderSession {
        ProviderSession {
            workspace: workspace.into(),
            token: SavedToken {
                scopes: vec![Scope::Provider],
                ..token("lqc_provider")
            },
        }
    }

    #[test]
    fn a_provider_sign_in_is_no_workspace_to_spend_from() {
        let mut config = two_workspaces();
        config.provider_session = Some(provider("seller"));
        assert_eq!(config.active_workspace(), Some("home"));
        assert_eq!(config.known_workspaces(), vec!["acme", "home"]);
        assert!(config.switch_to("seller").is_err());
        assert!(config.find_workspace("seller").is_err());
        assert_eq!(config.find_signed_in("seller").unwrap(), "seller");

        config.switch_to("acme").unwrap();
        config.sign_in("home", token("lqc_again"));
        assert_eq!(config.provider_session, Some(provider("seller")));
    }

    #[test]
    fn signing_out_of_a_workspace_ends_only_its_own_provider_sign_in() {
        let mut config = two_workspaces();
        config.provider_session = Some(provider("home"));
        config.sign_out("acme");
        assert_eq!(config.provider_session, Some(provider("home")));
        config.sign_out("home");
        assert_eq!(config.provider_session, None);
    }

    #[test]
    fn a_provider_sign_in_survives_the_config_file() {
        let mut config = two_workspaces();
        config.provider_session = Some(provider("seller"));
        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), config);
    }

    #[test]
    fn signing_out_of_one_workspace_keeps_the_others() {
        let mut config = two_workspaces();
        config.sign_out("home");
        assert_eq!(config.active_workspace(), None);
        assert_eq!(config.known_workspaces(), vec!["acme"]);
        assert!(config.api_key.is_none() && config.cli_token.is_none());
        config.switch_to("acme").unwrap();
        assert_eq!(config.api_key.as_deref(), Some("sk-liquid-acme"));
        assert_eq!(config.cli_token.as_deref(), Some("lqc_acme"));
    }

    #[test]
    fn a_workspace_shows_under_its_organization() {
        let name = |parent: Option<&str>, is_organization| crate::api::WorkspaceName {
            name: "Backend".into(),
            is_organization,
            parent_name: parent.map(str::to_string),
        };
        let show = |w| WorkspaceLabel::from(w).display();
        assert_eq!(show(name(Some("Acme"), false)), "Acme › Backend");
        assert_eq!(show(name(None, false)), "Personal › Backend");
        assert_eq!(show(name(None, true)), "Backend");
    }

    #[test]
    fn a_run_in_another_workspace_refuses_to_save() {
        let mut settings = Settings::resolve(two_workspaces(), "c".into(), env(&[]));
        settings.use_workspace("acme").unwrap();
        assert_eq!(settings.api_key.as_deref(), Some("sk-liquid-acme"));
        assert!(settings.save().is_err());
    }

    fn layered(dir: &Path, project: &str) -> Settings {
        let global = dir.join("global.toml");
        Config {
            api_key: Some("sk-liquid-g".into()),
            rank: Some("economy".into()),
            effort: Some("low".into()),
            ..Config::default()
        }
        .save(&global)
        .unwrap();
        let path = dir.join("p").join(".liquid").join("config.toml");
        if !project.is_empty() {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, project).unwrap();
        }
        let mut settings = Settings::resolve(Config::load(&global).unwrap(), global, env(&[]));
        settings.use_project(path).unwrap();
        settings
    }

    #[test]
    fn a_linked_folder_spends_with_the_key_of_its_project_and_the_key_stays_out_of_the_project_file()
     {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = layered(
            dir.path(),
            "[exchange_project]\nslug = \"hub\"\ntag = \"hub\"\n",
        );
        settings.config.project_keys.insert(
            "hub".into(),
            ProjectKey {
                workspace: "acme".into(),
                key: "sk-liquid-hub".into(),
            },
        );
        assert_eq!(settings.api_key.as_deref(), Some("sk-liquid-g"));
        settings.use_project_key();
        assert_eq!(settings.api_key.as_deref(), Some("sk-liquid-hub"));
        assert_eq!(settings.key_workspace(), Some("acme"));
        settings.save().unwrap();
        let global = fs::read_to_string(&settings.path).unwrap();
        assert!(global.contains("sk-liquid-hub"), "{global}");
        let local = fs::read_to_string(&settings.layer.as_ref().unwrap().path).unwrap();
        assert!(!local.contains("sk-liquid"), "{local}");
    }

    #[test]
    fn the_key_of_a_project_does_not_replace_a_key_from_the_environment_or_a_folder_without_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = layered(
            dir.path(),
            "[exchange_project]\nslug = \"other\"\ntag = \"other\"\n",
        );
        settings.config.project_keys.insert(
            "hub".into(),
            ProjectKey {
                workspace: "acme".into(),
                key: "sk-liquid-hub".into(),
            },
        );
        settings.use_project_key();
        assert_eq!(settings.api_key.as_deref(), Some("sk-liquid-g"));
        settings.key_from_env = true;
        settings.config.project_keys.insert(
            "other".into(),
            ProjectKey {
                workspace: "acme".into(),
                key: "sk-liquid-other".into(),
            },
        );
        settings.use_project_key();
        assert_eq!(settings.api_key.as_deref(), Some("sk-liquid-g"));
    }

    #[test]
    fn two_saves_in_one_run_both_reach_the_project_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = layered(dir.path(), "");
        settings.config.effort = Some("high".into());
        settings.save().unwrap();
        settings.config.effort = None;
        settings.save().unwrap();
        let path = settings.layer.as_ref().unwrap().path.clone();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("high"), "the second save removed it: {text}");
        settings.config.rank = Some("cheapest".into());
        settings.save().unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("cheapest"));
        settings.print_saved();
    }

    #[test]
    fn the_choice_picks_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        fs::create_dir_all(&sub).unwrap();
        project::Project {
            rank: Some("fastest".into()),
            ..Project::default()
        }
        .save(&project::new_path(dir.path()))
        .unwrap();
        let config = dir.path().join("cfg").join("config.toml");
        // SAFETY: no other test reads INFERENCE_CLI_CONFIG.
        unsafe { std::env::set_var("INFERENCE_CLI_CONFIG", &config) };
        let rank = |choice| Settings::load(choice, &sub).unwrap().config.rank;
        assert_eq!(rank(Choice::Auto).as_deref(), Some("fastest"));
        assert_eq!(rank(Choice::Local).as_deref(), Some("fastest"));
        assert_eq!(rank(Choice::Global), None);
        let none = tempfile::tempdir().unwrap();
        assert!(
            Settings::load(Choice::Auto, none.path())
                .unwrap()
                .layer
                .is_none()
        );
        let made = Settings::load(Choice::Local, none.path()).unwrap();
        assert_eq!(made.layer.unwrap().path, project::new_path(none.path()));
    }

    #[test]
    fn a_pinned_workspace_applies_in_memory_and_is_never_saved() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = layered(dir.path(), "workspace = \"acme\"\n");
        settings.config = {
            let mut config = two_workspaces();
            config.rank = Some("economy".into());
            config
        };
        settings
            .config
            .use_key("sk-liquid-home".into(), Some("home".into()));
        settings.api_key = settings.config.api_key.clone();
        settings.pin_workspace().unwrap();
        assert_eq!(settings.api_key.as_deref(), Some("sk-liquid-acme"));
        assert_eq!(settings.config.active_workspace(), Some("acme"));
        settings.config.effort = Some("high".into());
        settings.save().unwrap();
        let global = Config::load(&settings.path).unwrap();
        assert_eq!(global.api_key_workspace.as_deref(), Some("home"));
        assert_eq!(global.cli_workspace.as_deref(), Some("home"));
        assert_eq!(global.effort.as_deref(), Some("low"));
        assert!(
            fs::read_to_string(&settings.layer.as_ref().unwrap().path)
                .unwrap()
                .contains("high")
        );

        settings
            .config
            .use_key("sk-liquid-new".into(), Some("acme".into()));
        assert!(
            settings.save().is_err(),
            "a sign-in change under a pin is refused"
        );
    }

    #[test]
    fn a_pin_waits_for_trust_and_a_refusal_stops_the_run() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = layered(dir.path(), "workspace = \"acme\"\n");
        settings.config = two_workspaces();
        let before = settings.api_key.clone();
        let refused = settings.select_workspace(None, true, |_| bail!("not trusted"));
        assert!(refused.is_err());
        assert_eq!(settings.api_key, before, "nothing applied before trust");
        settings.select_workspace(None, true, |_| Ok(())).unwrap();
        assert_eq!(settings.config.active_workspace(), Some("acme"));
        assert!(!settings.switched());
    }

    #[test]
    fn a_folder_with_no_pin_asks_no_trust_and_uses_its_project_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = layered(
            dir.path(),
            "[exchange_project]\nslug = \"hub\"\ntag = \"hub\"\n",
        );
        settings.config.project_keys.insert(
            "hub".into(),
            ProjectKey {
                workspace: "acme".into(),
                key: "sk-liquid-hub".into(),
            },
        );
        settings
            .select_workspace(None, true, |_| panic!("nothing is pinned"))
            .unwrap();
        assert_eq!(settings.api_key.as_deref(), Some("sk-liquid-hub"));
    }

    #[test]
    fn a_pin_to_a_workspace_that_is_not_signed_in_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = layered(dir.path(), "workspace = \"nowhere\"\n");
        let e = format!("{:#}", settings.pin_workspace().unwrap_err());
        assert!(e.contains("arc login"), "{e}");
    }
}
