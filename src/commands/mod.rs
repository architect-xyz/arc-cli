//! The commands of `arc` that talk to the account gateway, the exchange and
//! the saved settings. Each file is one command group. This file holds what
//! they share.

pub mod api;
mod collections;
mod connect;
pub mod desktop;
mod doctor;
pub(crate) mod init;
mod jobs;
mod keys;
mod login;
pub mod mcp;
mod model;
mod orders;
pub mod project;
pub mod record;
mod setup;
mod workspace;
mod worktree;

use crate::api::{Account, Scope};
use crate::config::Settings;
use anyhow::{Context, Result, bail};
pub use collections::{Collections, Presets, collections, presets};
pub use connect::{connect, tools};
pub use doctor::doctor;
pub use init::{init, write_project};
pub use jobs::{DEFAULT_DAYS as DEFAULT_JOB_DAYS, Jobs, jobs};
pub use keys::{CreateKey, keys_create, keys_list, keys_revoke, keys_revoke_pick};
pub use login::{BrowserLogin, login_browser, login_key, logout, scope_names};
pub use model::{
    cap, model_alias, model_apply, model_in, model_open, models, save_alias, saved_message,
    set_model, zdr,
};
pub use orders::{
    DEFAULT_MAX_TOKENS as DEFAULT_ORDER_MAX_TOKENS, Orders, PlaceOrder, cancel as order_cancel,
    orders, parse_expiry, place as order_place,
};
pub use setup::setup;
pub use workspace::{
    refresh_label, whoami, workspace_balance, workspace_list, workspace_usage, workspace_use,
};
pub use worktree::{list as worktree_list, prune as worktree_prune, rm as worktree_rm};

const LOGIN_BROWSER_HINT: &str = "run `arc login --keys`";

/// The account gateway and the token, for a command that manages keys.
pub(crate) fn keys_session(settings: &Settings) -> Result<(Account, &str)> {
    if !settings.config.cli_scopes.contains(&Scope::Keys) {
        bail!("your token cannot manage API keys: {LOGIN_BROWSER_HINT}");
    }
    session(settings)
}

/// The account gateway and the token, for a command that reads the workspace.
pub(crate) fn session(settings: &Settings) -> Result<(Account, &str)> {
    let token = settings
        .config
        .cli_token
        .as_deref()
        .with_context(|| format!("not signed in with the browser: {LOGIN_BROWSER_HINT}"))?;
    let origin = settings
        .account_url
        .as_deref()
        .context("cannot tell where the account gateway is: set INFERENCE_ACCOUNT_URL")?;
    let mut account = Account::new(origin)?;
    if let Some(slug) = settings.config.cli_workspace.as_deref() {
        account = account.in_workspace(slug);
    }
    Ok((account, token))
}

/// Turns a refusal from the gateway into what the person should do.
pub(crate) fn explain(e: anyhow::Error) -> anyhow::Error {
    match e
        .downcast_ref::<crate::api::ApiError>()
        .map(|e| e.code.as_str())
    {
        Some("invalid_cli_token") => e.context(format!("the token ended: {LOGIN_BROWSER_HINT}")),
        Some("insufficient_scope") => e.context(format!(
            "the token does not have the scope this command needs: {LOGIN_BROWSER_HINT}"
        )),
        Some("permission_denied") => e.context(
            "you do not have the access that this needs; ask an owner or admin of the workspace",
        ),
        _ => e,
    }
}

/// A refusal of the saved key, in words for the person.
pub(crate) fn explain_key(e: anyhow::Error) -> anyhow::Error {
    match e
        .downcast_ref::<crate::api::ApiError>()
        .map(|e| e.status.as_u16())
    {
        Some(401) => e.context("the exchange did not accept the saved API key: run `arc login` for a new one"),
        Some(403) => e.context("the saved API key cannot read the account: make one with `arc keys create --scope read`"),
        _ => e,
    }
}
