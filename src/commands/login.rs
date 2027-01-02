//! Saving an API key, signing in with the browser and signing out.

use crate::api::{AccessToken, Account, DevicePoll, Key, KeyScope, NewKey, Scope};
use crate::config::{ProviderSession, SavedToken, Settings, WorkspaceLabel};
use crate::key_check;
use crate::ui::interactive;
use anyhow::{Context, Result, bail};
use chrono::Local;
use console::style;
use dialoguer::{Input, Password, Select, theme::ColorfulTheme};
use std::time::Duration;

/// Saves an API key, for the coding agents. Nothing is sent: the exchange
/// judges the key at the first request.
pub fn login_key(
    settings: &mut Settings,
    key: Option<String>,
    base_url: Option<String>,
) -> Result<()> {
    let key = match key {
        Some(key) => key,
        None if interactive() => Password::with_theme(&ColorfulTheme::default())
            .with_prompt("API key (sk-architect-…, input hidden)")
            .interact()?,
        None => bail!("pass --key, or run in a terminal to be asked"),
    };
    let key = key.trim().to_string();
    if !(key.starts_with("sk-liquid-") || key.starts_with("sk-architect-")) {
        bail!(
            "that does not look like an Architect Inference key: keys start with `sk-architect-` or `sk-liquid-`"
        );
    }
    if let Some(url) = base_url {
        settings.config.base_url = Some(crate::api::normalize_origin(&url)?);
    }
    settings.config.use_key(key, None);
    settings.save()?;
    println!(
        "{} key saved to {}",
        style("✓").green().bold(),
        settings.path.display()
    );
    Ok(())
}

/// What `arc login` asks the person to approve.
pub struct BrowserLogin {
    pub write: bool,
    pub keys: bool,
    /// Also ask for the right to list and make projects.
    pub projects: bool,
    pub open_browser: bool,
    pub base_url: Option<String>,
    pub account_url: Option<String>,
    /// Also create a `spend` API key with this name and save it.
    pub key_name: Option<String>,
}

/// Builds the public name for a key `arc` creates for the person. A label
/// (the person's name, typed at `arc login`) sits inside brackets, and the
/// local date and time let the person see which `arc login` made the key.
/// Cut to 64 characters, the exchange's limit.
pub fn key_name_with_label(label: &str) -> String {
    let stamp = Local::now().format("%Y-%m-%d %H:%M").to_string();
    let label = label.trim();
    let name = if label.is_empty() {
        format!("arc {stamp}")
    } else {
        format!("arc [{label}] {stamp}")
    };
    name.chars().take(64).collect()
}

/// Asks the person for a label that names the key in the workspace list, so
/// a workspace with keys from several people can tell them apart. The person
/// usually types their own name. An empty answer, an answer with only
/// whitespace, and a non-interactive terminal all skip the label, and the
/// key name falls back to the stamp alone.
fn ask_for_label() -> Option<String> {
    if !interactive() {
        return None;
    }
    let answer = Input::<String>::with_theme(&ColorfulTheme::default())
        .with_prompt("Name the key (your name, optional)")
        .allow_empty(true)
        .interact_text()
        .ok()?;
    let answer = answer.trim();
    if answer.is_empty() {
        None
    } else {
        Some(answer.to_string())
    }
}

/// Signs in through the browser and keeps the token that the person approves.
///
/// The token manages the workspace (guardrails, and with `--keys`, API keys).
/// It cannot place jobs. With `key_name`, the request includes the `keys`
/// scope, and the command creates a `spend` key with that name and saves it
/// for the coding agents. The key is not printed.
pub async fn login_browser(settings: &mut Settings, login: BrowserLogin) -> Result<()> {
    let (token, account, has_key) = sign_in_browser(settings, &login).await?;
    if has_key {
        return Ok(());
    }
    if interactive() {
        return choose_key(settings, &account, &token, login.key_name).await;
    }
    // A token with the `keys` scope issues a key for this workspace even
    // without `key_name`.
    let Some(name) = login.key_name.or_else(|| {
        token
            .scopes
            .contains(&Scope::Keys)
            .then(|| key_name_with_label(""))
    }) else {
        println!(
            "{} no API key for {} is saved. Run `arc login` again to make one, or `arc login --key` to paste one.",
            style("!").yellow().bold(),
            style(&token.workspace).bold()
        );
        return Ok(());
    };
    make_key(settings, &account, &token, &name).await
}

/// Asks the person to approve a request in the browser, waits, and saves the
/// token. Returns the token, the client that acts in its workspace, and
/// whether the workspace already has a saved key.
pub async fn sign_in_browser(
    settings: &mut Settings,
    login: &BrowserLogin,
) -> Result<(AccessToken, Account, bool)> {
    if let Some(url) = login.base_url.clone() {
        let url = crate::api::normalize_origin(&url)?;
        settings.config.base_url = Some(url.clone());
        if settings.config.app_url.is_none() {
            settings.app_url = crate::api::derive_app_url(&url);
        }
        if settings.config.account_url.is_none() {
            settings.account_url = crate::api::derive_account_url(&url);
        }
        settings.base_url = url;
    }
    if let Some(url) = login.account_url.clone() {
        let url = crate::api::normalize_origin(&url)?;
        settings.config.account_url = Some(url.clone());
        settings.account_url = Some(url);
    }
    let mut scopes = vec![Scope::Read];
    if login.write {
        scopes.push(Scope::Write);
    }
    if login.keys || login.key_name.is_some() {
        scopes.push(Scope::Keys);
    }
    if login.projects {
        scopes.push(Scope::Projects);
    }
    let mut notes = vec![];
    if login.write || login.keys {
        notes.push(
            "This asks for more than read access: you must be an owner or admin and sign in again."
                .to_string(),
        );
    }
    if let Some(name) = &login.key_name {
        notes.push(format!(
            "After you approve, the command creates an API key named {name} for this computer and saves it. \
             If you are not an owner or admin, ask one for a key and run `arc login --key`."
        ));
    }
    let (token, account) =
        approve_in_browser(settings, &scopes, &notes, login.open_browser, "arc login").await?;
    settings.config.sign_in(
        &token.workspace,
        SavedToken {
            token: token.access_token.clone(),
            scopes: token.scopes.clone(),
            expires_at: Some(token.expires_at.clone()),
        },
    );
    // The label is a courtesy. A gateway that cannot name the workspace
    // leaves the handle in its place.
    if let Ok(name) = account.workspace_name(&token.access_token).await {
        settings
            .config
            .workspace_labels
            .insert(token.workspace.clone(), WorkspaceLabel::from(name));
    }
    let has_key = switch_key(settings, &token.workspace).await;
    settings.save()?;
    let rights = scope_names(&settings.config.cli_scopes);
    println!(
        "{} signed in to {} ({}) until {}",
        style("✓").green().bold(),
        style(settings.config.workspace_display(&token.workspace)).bold(),
        rights,
        token.expires_at.get(..10).unwrap_or(&token.expires_at)
    );
    Ok((token, account, has_key))
}

/// Asks the person to approve `scopes` in the browser and waits. Saves
/// nothing. Returns the token and the client that acts in its workspace.
/// `command` is what to run again after a request that ended.
async fn approve_in_browser(
    settings: &Settings,
    scopes: &[Scope],
    notes: &[String],
    open_browser: bool,
    command: &str,
) -> Result<(AccessToken, Account)> {
    let account_url = settings.account_url.clone().context(
        "cannot tell where the account gateway is: set INFERENCE_ACCOUNT_URL (for example http://localhost:8081)",
    )?;
    let app_url = settings.app_url.clone().context(
        "cannot tell where the web application is: set INFERENCE_APP_URL (for example http://localhost:5273)",
    )?;
    let account = Account::new(&account_url)?;
    let request = account.start_device_login(scopes).await?;
    let url = request.verification_url(&app_url);
    println!(
        "To sign in, open:\n\n  {}\n",
        style(&url).color256(crate::ui::BLUE).underlined()
    );
    println!(
        "and check that the page shows this code: {}",
        style(&request.user_code).bold()
    );
    println!(
        "{}",
        style("The page lets you pick the workspace that the sign-in is for.").dim()
    );
    for note in notes {
        println!("{}", style(note).dim());
    }
    if open_browser {
        crate::browser::open(&url);
    }
    println!("{}", style("Waiting for you to approve…").dim());

    let ended = format!("the request ended before you approved it; run `{command}` again");
    let mut wait = Duration::from_secs(request.interval.max(1));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(request.expires_in);
    let token = loop {
        tokio::time::sleep(wait).await;
        if tokio::time::Instant::now() >= deadline {
            bail!("{ended}");
        }
        match account.poll_device_login(&request.device_code).await {
            Ok(DevicePoll::Granted(token)) => break token,
            Ok(DevicePoll::Pending) => {}
            Ok(DevicePoll::SlowDown) => wait += Duration::from_secs(5),
            Err(e) => match e
                .downcast_ref::<crate::api::ApiError>()
                .map(|e| e.code.as_str())
            {
                Some("access_denied") => bail!("you denied the request in the browser"),
                Some("expired_token") => bail!("{ended}"),
                _ => return Err(e.context("could not check the request")),
            },
        }
    };
    let account = account.in_workspace(&token.workspace);
    Ok((token, account))
}

/// Signs in to answer reservations for the providers of a workspace and to
/// manage them. The
/// other sign-in, the keys and the active workspace stay as they are.
pub async fn login_provider(settings: &mut Settings, open_browser: bool) -> Result<()> {
    let notes = [
        "Pick the workspace that owns the provider. You must be an owner or admin of it."
            .to_string(),
    ];
    let (token, account) = approve_in_browser(
        settings,
        &[Scope::Provider, Scope::ProviderManage],
        &notes,
        open_browser,
        "arc login --provider",
    )
    .await?;
    if !token.scopes.contains(&Scope::Provider) {
        bail!("the exchange did not give provider access; nothing is saved");
    }
    if let Ok(name) = account.workspace_name(&token.access_token).await {
        settings
            .config
            .workspace_labels
            .insert(token.workspace.clone(), WorkspaceLabel::from(name));
    }
    let shown = settings.config.workspace_display(&token.workspace);
    let until = token
        .expires_at
        .get(..10)
        .unwrap_or(&token.expires_at)
        .to_string();
    settings.config.provider_session = Some(ProviderSession {
        workspace: token.workspace,
        token: SavedToken {
            token: token.access_token,
            scopes: token.scopes,
            expires_at: Some(token.expires_at),
        },
    });
    settings.save()?;
    println!(
        "{} signed in as a provider for {} until {until}",
        style("✓").green().bold(),
        style(shown).bold(),
    );
    Ok(())
}

/// Makes a `spend` key named `name` in the workspace of `token` and saves it
/// for the coding agents. The key is not printed, because a terminal keeps a
/// scrollback.
///
/// The key ends at the same time as `token`. A key that outlasts the sign-in
/// that approved it is harder for the person to reason about, and the
/// approval screen already asked for the lifetime.
async fn make_key(
    settings: &mut Settings,
    account: &Account,
    token: &AccessToken,
    name: &str,
) -> Result<()> {
    // No lifetime makes a key that never expires, so an end that cannot be read
    // or is already past gets the shortest.
    let expires_in_days = Some(token.days_until_expiry().unwrap_or(1));
    let key = NewKey {
        name,
        scope: KeyScope::Spend,
        expires_in_days,
        spend_limit_usd: None,
        spend_limit_period: None,
        preset_constraint_slug: None,
    };
    let issued = account
        .issue_key(&token.access_token, &key)
        .await
        .map_err(super::explain)
        .context("signed in, but no API key was made; run `arc keys create --save`")?;
    settings
        .config
        .use_key(issued.api_key, Some(token.workspace.clone()));
    settings.save()?;
    let ends = match expires_in_days {
        Some(1) => ", ends in 1 day".to_string(),
        Some(days) => format!(", ends in {days} days"),
        None => String::new(),
    };
    println!(
        "{} created key {} ({}){ends} and saved it to {}. Coding agents use it now.",
        style("✓").green().bold(),
        style(name).bold(),
        issued.key_id,
        settings.path.display()
    );
    Ok(())
}

/// The keys that a coding agent can use: not revoked, not ended, and able to
/// place jobs.
fn usable_keys(keys: Vec<Key>, today: &str) -> Vec<Key> {
    keys.into_iter()
        .filter(|k| {
            k.revoked_at.is_none()
                && k.permissions.can_write
                && k.expires_at
                    .as_deref()
                    .and_then(|t| t.get(..10))
                    .is_none_or(|day| day >= today)
        })
        .collect()
}

/// Asks what key the coding agents use in the workspace that was just signed
/// in to: a new one, one that the person already has, or none. The exchange
/// shows a key's secret once, so an existing key is one that the person
/// pastes. The list of the workspace's keys says which one to look for.
///
/// `preset_name` comes from `--key-name` and is used as-is, so a scripted
/// caller keeps control of the name. With none, the person is asked for a
/// label (usually their name) and the name becomes `arc [label] <stamp>`.
async fn choose_key(
    settings: &mut Settings,
    account: &Account,
    token: &AccessToken,
    preset_name: Option<String>,
) -> Result<()> {
    let can_make = token.scopes.contains(&Scope::Keys);
    let workspace = settings.config.workspace_display(&token.workspace);
    let existing = if can_make {
        match account.list_keys(&token.access_token).await {
            Ok(keys) => usable_keys(keys, &super::workspace::today()),
            Err(_) => vec![],
        }
    } else {
        vec![]
    };
    println!(
        "\nNo API key is saved for {}. The key decides which workspace's models and own clouds you see, and which balance pays, so `arc claude`, `arc model` and the other agents need one.",
        style(&workspace).bold()
    );
    if !can_make {
        println!(
            "{}",
            style("This sign-in cannot make a key. `arc login --keys` signs in with that right.")
                .dim()
        );
    }
    if !existing.is_empty() {
        println!(
            "{}",
            style("Keys in this workspace that agents can use:").dim()
        );
        for k in &existing {
            let used = k.last_used_at.as_deref().and_then(|t| t.get(..10));
            println!(
                "  {}  {}  {}",
                k.name,
                style(&k.key_id).dim(),
                style(used.map_or("never used".to_string(), |d| format!("used {d}"))).dim()
            );
        }
    }
    let mut items: Vec<String> = vec![];
    if can_make {
        items.push("Make a new key".to_string());
    }
    items.push("Use a key that I already have (paste it)".to_string());
    items.push("Skip: agents and models wait until a key is saved".to_string());
    let theme = ColorfulTheme::default();
    let Some(choice) = Select::with_theme(&theme)
        .with_prompt("API key")
        .items(&items)
        .default(0)
        .interact_opt()?
    else {
        return Ok(());
    };
    let choice = if can_make { choice } else { choice + 1 };
    match choice {
        0 => {
            let name = match preset_name {
                Some(name) => name,
                None => key_name_with_label(&ask_for_label().unwrap_or_default()),
            };
            make_key(settings, account, token, &name).await?
        }
        1 => paste_key(settings, &token.workspace).await?,
        _ => println!(
            "{}",
            style("no key saved: run `arc login` again, or `arc login --key`").dim()
        ),
    }
    Ok(())
}

/// Saves a key that the person pastes, after the exchange confirms that it
/// spends from `workspace`.
async fn paste_key(settings: &mut Settings, workspace: &str) -> Result<()> {
    let key = Password::with_theme(&ColorfulTheme::default())
        .with_prompt("API key (sk-architect-…, input hidden)")
        .interact()?;
    let key = key.trim().to_string();
    if !(key.starts_with("sk-liquid-") || key.starts_with("sk-architect-")) {
        bail!(
            "that does not look like an Architect Inference key: keys start with `sk-architect-` or `sk-liquid-`"
        );
    }
    match key_check::workspace_of(settings, &key).await {
        Ok(Some(found)) if found != workspace => bail!(
            "that key spends from {}, not {}: no key was saved",
            settings.config.workspace_display(&found),
            settings.config.workspace_display(workspace)
        ),
        Ok(_) => {}
        Err(e) if key_check::key_refused(&e) => {
            bail!("the exchange refused that key: it is revoked, ended or wrong")
        }
        Err(e) => println!(
            "{} cannot check the key now ({e:#}); it is saved, and a launch checks it",
            style("!").yellow().bold()
        ),
    }
    settings.config.use_key(key, Some(workspace.to_string()));
    settings.save()?;
    println!(
        "{} key saved for {}",
        style("✓").green().bold(),
        style(settings.config.workspace_display(workspace)).bold()
    );
    Ok(())
}

/// Makes the saved key of `workspace` the active key and prints what changed.
/// Returns whether a key is active. If the file does not record the workspace
/// of the active key, the exchange names it. A key that the exchange refuses
/// is removed. A key that the exchange cannot check stays, and a launch checks
/// it.
async fn switch_key(settings: &mut Settings, workspace: &str) -> bool {
    let before = settings.config.api_key.clone();
    let active_in = match (&before, settings.config.api_key_workspace.clone()) {
        (None, _) => None,
        (Some(_), Some(known)) => Some(known),
        (Some(key), None) => match key_check::workspace_of(settings, key).await {
            Ok(found) => found,
            Err(e) if key_check::key_refused(&e) => {
                println!(
                    "{} the saved API key no longer works, so it was removed",
                    style("!").yellow().bold()
                );
                settings.config.api_key = None;
                None
            }
            Err(e) => {
                println!(
                    "{} cannot check which workspace the saved API key spends from ({e:#}). \
                     An agent starts only after the check succeeds.",
                    style("!").yellow().bold()
                );
                None
            }
        },
    };
    let set_aside = active_in
        .as_deref()
        .filter(|found| *found != workspace)
        .map(str::to_string);
    let has_key = settings.config.switch_workspace(workspace, active_in);
    if let Some(other) = set_aside {
        println!(
            "{} the API key you had belongs to {}. It is kept, and agents use it again when you switch back there",
            style("arc").color256(crate::ui::BLUE).bold(),
            style(settings.config.workspace_display(&other)).bold()
        );
    }
    if has_key && settings.config.api_key != before {
        println!(
            "{} coding agents now use the saved key of {}",
            style("✓").green().bold(),
            style(workspace).bold()
        );
    }
    has_key
}

/// Forgets one workspace, or with `workspace` of `None`, every token and key.
pub fn logout(settings: &mut Settings, workspace: Option<&str>) -> Result<()> {
    if let Some(typed) = workspace {
        let workspace = settings.config.find_signed_in(typed)?;
        let shown = settings.config.workspace_display(&workspace);
        settings.config.sign_out(&workspace);
        settings.save()?;
        println!(
            "{} signed out of {}",
            style("✓").green().bold(),
            style(shown).bold()
        );
        match settings.config.active_workspace() {
            Some(active) => println!(
                "{}",
                style(format!(
                    "still active: {}",
                    settings.config.workspace_display(active)
                ))
                .dim()
            ),
            None if !settings.config.known_workspaces().is_empty() => println!(
                "{}",
                style("no workspace is active: run `arc workspace use`").dim()
            ),
            None => {}
        }
        return Ok(());
    }
    settings.config.api_key = None;
    settings.config.api_key_workspace = None;
    settings.config.workspace_keys.clear();
    settings.config.cli_token = None;
    settings.config.cli_workspace = None;
    settings.config.cli_scopes.clear();
    settings.config.cli_expires_at = None;
    settings.config.cli_sessions.clear();
    settings.config.provider_session = None;
    settings.config.workspace_labels.clear();
    settings.save()?;
    println!("keys and tokens removed from {}", settings.path.display());
    println!(
        "{}",
        style("A token stays valid on the server until it expires. Revoke it in the console.")
            .dim()
    );
    if settings.key_from_env {
        println!("ARCHITECT_API_KEY is still set in this shell");
    }
    Ok(())
}

pub fn scope_names(scopes: &[Scope]) -> String {
    scopes
        .iter()
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::path::Path;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn key(id: &str, spend: bool, revoked: bool, expires: Option<&str>) -> Key {
        serde_json::from_value(serde_json::json!({
            "key_id": id,
            "name": id,
            "created_at": "2026-01-01T00:00:00Z",
            "revoked_at": revoked.then_some("2026-02-01T00:00:00Z"),
            "expires_at": expires,
            "permissions": { "can_write": spend, "can_read": true },
        }))
        .unwrap()
    }

    /// An account gateway that approves a sign-in to `seller` at the first
    /// poll, with `scope`. Returns its origin and the bodies it received.
    async fn gateway(scope: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(vec![]));
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = vec![];
                let mut part = [0u8; 4096];
                loop {
                    let text = String::from_utf8_lossy(&request).into_owned();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length = head
                            .lines()
                            .filter_map(|line| line.split_once(':'))
                            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                            .map_or(0, |(_, value)| value.trim().parse().unwrap());
                        if body.len() >= length {
                            break;
                        }
                    }
                    let read = socket.read(&mut part).await.unwrap();
                    if read == 0 {
                        break;
                    }
                    request.extend_from_slice(&part[..read]);
                }
                let text = String::from_utf8_lossy(&request).into_owned();
                let body = if text.starts_with("POST /v1/cli/device ") {
                    serde_json::json!({
                        "device_code": "d", "user_code": "ABCD-EFGH",
                        "verification_path": "/cli/auth",
                        "expires_in": 60, "interval": 1,
                    })
                } else if text.starts_with("POST /v1/cli/token ") {
                    serde_json::json!({
                        "access_token": "lqc_provider", "token_type": "Bearer",
                        "scopes": [scope], "scope": scope, "workspace": "seller",
                        "expires_at": "2099-01-01T00:00:00Z",
                    })
                } else {
                    serde_json::json!({ "name": "Seller", "is_organization": true })
                }
                .to_string();
                log.lock().unwrap().push(text);
                let reply = format!(
                    "HTTP/1.1 200 X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        (origin, seen)
    }

    /// Settings of a buyer signed in to `buyer` with a key, saved in `dir`.
    fn buyer(dir: &Path, account_url: &str) -> Settings {
        let mut config = Config {
            account_url: Some(account_url.into()),
            app_url: Some("http://127.0.0.1:9".into()),
            ..Config::default()
        };
        config.sign_in(
            "buyer",
            SavedToken {
                token: "lqc_buyer".into(),
                scopes: vec![Scope::Read, Scope::Keys],
                expires_at: Some("2099-01-01T00:00:00Z".into()),
            },
        );
        config.use_key("sk-architect-test".into(), Some("buyer".into()));
        Settings::resolve(config, dir.join("config.toml"), |_| None)
    }

    #[tokio::test]
    async fn a_provider_sign_in_leaves_the_buyer_sign_in_and_key() {
        let dir = tempfile::tempdir().unwrap();
        let (origin, seen) = gateway("provider").await;
        let mut settings = buyer(dir.path(), &origin);
        let before = settings.config.clone();
        login_provider(&mut settings, false).await.unwrap();

        assert!(seen.lock().unwrap()[0].contains(r#""scopes":["provider","provider_manage"]"#));
        let mut saved = Config::load(&dir.path().join("config.toml")).unwrap();
        let provider = saved.provider_session.take().unwrap();
        assert_eq!(provider.workspace, "seller");
        assert_eq!(provider.token.token, "lqc_provider");
        assert_eq!(provider.token.scopes, vec![Scope::Provider]);
        assert_eq!(saved.workspace_display("seller"), "Seller");
        saved.workspace_labels.clear();
        assert_eq!(saved, before);

        logout(&mut settings, None).unwrap();
        let saved = Config::load(&dir.path().join("config.toml")).unwrap();
        assert_eq!(saved.provider_session, None);
        assert_eq!(saved.cli_token, None);
    }

    #[tokio::test]
    async fn a_token_without_provider_access_is_not_saved() {
        let dir = tempfile::tempdir().unwrap();
        let (origin, _) = gateway("read").await;
        let mut settings = buyer(dir.path(), &origin);
        let before = settings.config.clone();
        let e = login_provider(&mut settings, false).await.unwrap_err();
        assert!(
            e.to_string().contains("did not give provider access"),
            "{e}"
        );
        assert_eq!(settings.config, before);
    }

    #[test]
    fn only_a_live_key_that_places_jobs_is_offered() {
        let keys = vec![
            key("ok", true, false, None),
            key("read-only", false, false, None),
            key("revoked", true, true, None),
            key("ended", true, false, Some("2026-01-02T00:00:00Z")),
            key("later", true, false, Some("2099-01-02T00:00:00Z")),
        ];
        let names: Vec<_> = usable_keys(keys, "2026-10-27")
            .into_iter()
            .map(|k| k.key_id)
            .collect();
        assert_eq!(names, vec!["ok", "later"]);
    }

    #[test]
    fn a_label_sits_in_brackets_and_the_name_fits_the_server_limit() {
        let name = key_name_with_label("Tin Chung");
        assert!(name.starts_with("arc [Tin Chung] "));
        assert!(name.len() <= 64);
    }

    #[test]
    fn an_empty_label_leaves_the_brackets_out() {
        let name = key_name_with_label("");
        assert!(name.starts_with("arc "));
        assert!(!name.contains('['));
    }

    #[test]
    fn days_until_expiry_rounds_to_the_nearest_day() {
        let future = (chrono::Utc::now() + chrono::Duration::days(7) + chrono::Duration::hours(3))
            .to_rfc3339();
        let token = AccessToken {
            access_token: "x".to_string(),
            scopes: vec![Scope::Keys],
            workspace: "w".to_string(),
            expires_at: future,
        };
        assert_eq!(token.days_until_expiry(), Some(7));
    }

    #[test]
    fn a_sign_in_with_less_than_a_day_left_gives_a_one_day_key() {
        let soon = (chrono::Utc::now() + chrono::Duration::hours(23)).to_rfc3339();
        let token = AccessToken {
            access_token: "x".to_string(),
            scopes: vec![Scope::Keys],
            workspace: "w".to_string(),
            expires_at: soon,
        };
        assert_eq!(token.days_until_expiry(), Some(1));
    }

    #[test]
    fn a_key_made_minutes_after_a_two_day_approval_lasts_two_days() {
        let end = (chrono::Utc::now() + chrono::Duration::days(2) - chrono::Duration::minutes(5))
            .to_rfc3339();
        let token = AccessToken {
            access_token: "x".to_string(),
            scopes: vec![Scope::Keys],
            workspace: "w".to_string(),
            expires_at: end,
        };
        assert_eq!(token.days_until_expiry(), Some(2));
    }

    #[test]
    fn days_until_expiry_is_none_for_past_dates() {
        let past = "2020-01-01T00:00:00Z".to_string();
        let token = AccessToken {
            access_token: "x".to_string(),
            scopes: vec![Scope::Keys],
            workspace: "w".to_string(),
            expires_at: past,
        };
        assert_eq!(token.days_until_expiry(), None);
    }
}
