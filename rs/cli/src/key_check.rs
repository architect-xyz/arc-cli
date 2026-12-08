//! Checks that an agent spends from the workspace of the sign-in.
//!
//! The sign-in and the saved API key can belong to different workspaces. With
//! a sign-in, an agent starts only when the exchange confirms that the key
//! spends from the workspace of the sign-in. Without a sign-in, the key is used
//! with no check. An exchange that does not name the workspace of a key cannot
//! do the check, so the agent starts with a warning.

use crate::api::{ApiError, Exchange};
use crate::config::{Config, Settings};
use anyhow::{Context, Result, anyhow};
use console::style;
use reqwest::StatusCode;

/// The workspace that `key` spends from, as the exchange states it. `None`
/// when the exchange does not name it.
pub async fn workspace_of(settings: &Settings, key: &str) -> Result<Option<String>> {
    Ok(Exchange::new(&settings.base_url)?
        .limits(key)
        .await?
        .workspace)
}

/// Whether the exchange refused the key with a 401, because the key is
/// revoked, expired or unknown. Other failures, such as a network error, say
/// nothing about the key.
pub fn key_refused(e: &anyhow::Error) -> bool {
    e.downcast_ref::<ApiError>()
        .is_some_and(|e| e.status == StatusCode::UNAUTHORIZED)
}

/// Returns the key for an agent. With a sign-in, the key must spend from the
/// workspace of the sign-in, or no agent starts. A recorded match sends no
/// request, because a key cannot move to another workspace.
pub async fn checked_key(settings: &Settings) -> Result<&str> {
    let key = settings.require_key()?;
    let Some(signed_in) = settings.signed_in_workspace() else {
        return Ok(key);
    };
    if settings.key_workspace() == Some(signed_in) {
        return Ok(key);
    }
    let actual = workspace_of(settings, key).await.with_context(|| {
        format!(
            "cannot check that the API key spends from workspace {signed_in}, so no agent starts"
        )
    })?;
    let Some(actual) = actual else {
        eprintln!(
            "{} the exchange does not say which workspace the API key spends from, so `arc` cannot check that it is {signed_in}",
            style("!").yellow().bold()
        );
        return Ok(key);
    };
    if actual != signed_in {
        return Err(mismatch(settings.key_from_env, signed_in, &actual));
    }
    if !settings.key_from_env {
        confirm(settings, key, &actual);
    }
    Ok(key)
}

fn mismatch(from_env: bool, signed_in: &str, actual: &str) -> anyhow::Error {
    if from_env {
        anyhow!(
            "ARCHITECT_API_KEY spends from workspace {actual}, but `arc login` signed in to {signed_in}. \
             Unset ARCHITECT_API_KEY, or run `arc logout` to use the key without a sign-in."
        )
    } else {
        anyhow!(
            "the saved API key spends from workspace {actual}, but you are signed in to {signed_in}. \
             Run `arc login` to switch to a key for {signed_in}."
        )
    }
}

/// Records the workspace of `key` in the config file, so the next launch
/// sends no request. Nothing is written when the file now holds another key.
/// An error is ignored, because the next launch asks the exchange again.
fn confirm(settings: &Settings, key: &str, workspace: &str) {
    let Ok(mut config) = Config::load(&settings.path) else {
        return;
    };
    if config.api_key.as_deref() != Some(key) {
        return;
    }
    config.api_key_workspace = Some(workspace.to_string());
    let _ = config.save(&settings.path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Nothing listens here, so a request fails at once.
    const CLOSED: &str = "http://127.0.0.1:9";

    /// Settings signed in to workspace `a`, saved in `dir`.
    fn signed_in(dir: &Path, base_url: &str, api_key_workspace: Option<&str>) -> Settings {
        let config = Config {
            api_key: Some("sk-liquid-a".into()),
            api_key_workspace: api_key_workspace.map(str::to_string),
            cli_token: Some("lqc_t".into()),
            cli_workspace: Some("a".into()),
            base_url: Some(base_url.into()),
            ..Config::default()
        };
        let path = dir.join("config.toml");
        config.save(&path).unwrap();
        Settings::resolve(config, path, |_| None)
    }

    /// An exchange that answers every request with `status` and `body`.
    async fn exchange(status: u16, body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = [0u8; 4096];
                let _ = socket.read(&mut request).await;
                let reply = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        origin
    }

    #[tokio::test]
    async fn a_key_of_another_workspace_starts_no_agent() {
        let dir = tempfile::tempdir().unwrap();
        let origin = exchange(200, r#"{"workspace":"b","access":"spend"}"#).await;
        let e = checked_key(&signed_in(dir.path(), &origin, None))
            .await
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("spends from workspace b, but you are signed in to a"),
            "{e}"
        );
        assert!(e.contains("`arc login`"), "{e}");
        let saved = Config::load(&dir.path().join("config.toml")).unwrap();
        assert_eq!(saved.api_key_workspace, None);
    }

    #[tokio::test]
    async fn a_match_is_recorded_and_needs_no_second_request() {
        let dir = tempfile::tempdir().unwrap();
        let origin = exchange(200, r#"{"workspace":"a"}"#).await;
        let settings = signed_in(dir.path(), &origin, None);
        assert_eq!(checked_key(&settings).await.unwrap(), "sk-liquid-a");
        let mut saved = Config::load(&settings.path).unwrap();
        assert_eq!(saved.api_key_workspace.as_deref(), Some("a"));
        saved.base_url = Some(CLOSED.into());
        let again = Settings::resolve(saved, settings.path.clone(), |_| None);
        assert_eq!(checked_key(&again).await.unwrap(), "sk-liquid-a");
    }

    #[tokio::test]
    async fn a_key_that_cannot_be_checked_starts_no_agent() {
        let dir = tempfile::tempdir().unwrap();
        for recorded in [None, Some("b")] {
            let e = checked_key(&signed_in(dir.path(), CLOSED, recorded))
                .await
                .unwrap_err();
            assert!(format!("{e:#}").contains("no agent starts"), "{e:#}");
        }
    }

    #[tokio::test]
    async fn a_refused_key_is_told_apart_from_a_network_failure() {
        let dir = tempfile::tempdir().unwrap();
        let origin = exchange(
            401,
            r#"{"error":{"code":"invalid_api_key","message":"revoked"}}"#,
        )
        .await;
        let refused = workspace_of(&signed_in(dir.path(), &origin, None), "k").await;
        assert!(key_refused(&refused.unwrap_err()));
        let closed = workspace_of(&signed_in(dir.path(), CLOSED, None), "k").await;
        assert!(!key_refused(&closed.unwrap_err()));
    }

    #[tokio::test]
    async fn an_exchange_that_does_not_name_the_workspace_starts_the_agent() {
        let dir = tempfile::tempdir().unwrap();
        let origin = exchange(200, r#"{"access":"spend"}"#).await;
        let settings = signed_in(dir.path(), &origin, None);
        assert_eq!(checked_key(&settings).await.unwrap(), "sk-liquid-a");
        let saved = Config::load(&settings.path).unwrap();
        assert_eq!(saved.api_key_workspace, None);
    }

    #[tokio::test]
    async fn without_a_sign_in_the_key_is_used_with_no_check() {
        let config = Config {
            api_key: Some("sk-liquid-a".into()),
            base_url: Some(CLOSED.into()),
            ..Config::default()
        };
        let settings = Settings::resolve(config, "c".into(), |_| None);
        assert_eq!(checked_key(&settings).await.unwrap(), "sk-liquid-a");
    }
}
