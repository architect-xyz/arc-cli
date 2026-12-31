//! A key for one run of a coding agent.
//!
//! An agent that holds the saved key can leak it to any host that it guesses,
//! and the key then spends until someone notices. So a run asks the exchange
//! for a session key made by the saved key, gives the agent that, and revokes
//! it when the run ends. A session key has the grade of the saved key and ends
//! after a day at the latest, so a leak costs at most a day of one session. The
//! saved key stays in the config file and never enters the agent's process.
//!
//! The exchange refuses to delegate from a key with a spend limit and from a
//! session key. An older exchange has no route for it. In each case the run
//! uses the saved key, as before, and says so once.

use crate::api::{ApiError, Exchange};
use crate::config::Settings;
use console::style;
use reqwest::StatusCode;

/// How long a session key lives when the run does not end it. The exchange
/// allows a day at most.
const TTL_SECONDS: u64 = 24 * 60 * 60;

/// The key of one run, with what the run needs to end it.
pub struct SessionKey {
    key_id: String,
    api_key: String,
    /// The key that made it, which alone can revoke it.
    parent: String,
    base_url: String,
}

impl SessionKey {
    pub fn id(&self) -> &str {
        &self.key_id
    }

    pub fn api_key(&self) -> &str {
        &self.api_key
    }

    /// Ends the key. The exchange ends it after a day in any case, so a
    /// failure is reported and does not fail the run.
    pub async fn revoke(self) {
        let Ok(exchange) = Exchange::new(&self.base_url) else {
            return;
        };
        if let Err(e) = exchange
            .revoke_session_key(&self.parent, &self.key_id)
            .await
        {
            eprintln!(
                "{} cannot revoke the session key {}; it expires in a day: {e:#}",
                style("note:").yellow().bold(),
                self.key_id
            );
        }
    }
}

/// Asks the exchange for a session key made by `parent`, for a run of `tool`.
/// `None` means the run uses `parent`: the setting is off, the exchange cannot
/// or will not delegate, or it cannot be reached. The run then starts as
/// before, so a refusal never stops a person from working.
pub async fn mint(settings: &Settings, parent: &str, tool: &str) -> Option<SessionKey> {
    if settings.config.session_key == Some(false) {
        return None;
    }
    let exchange = Exchange::new(&settings.base_url).ok()?;
    let name = format!(
        "arc {tool} {}",
        chrono_free_timestamp(crate::session::now_secs())
    );
    match exchange.issue_session_key(parent, &name, TTL_SECONDS).await {
        Ok(issued) => Some(SessionKey {
            key_id: issued.key_id,
            api_key: issued.api_key,
            parent: parent.to_string(),
            base_url: settings.base_url.clone(),
        }),
        Err(e) => {
            explain(&e);
            None
        }
    }
}

/// Says why the run uses the saved key. A session key that is refused as the
/// maker of another is the ordinary case of `arc` inside a `arc` run,
/// and needs no note. An exchange without the route is older than this
/// command, and needs none either.
fn explain(e: &anyhow::Error) {
    let refusal = e.downcast_ref::<ApiError>();
    match refusal.map(|r| (r.status, r.code.as_str())) {
        Some((StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED, _)) => {}
        Some((_, "key_cannot_delegate")) if is_session_key_refusal(refusal) => {}
        Some((_, "key_cannot_delegate" | "limit_reached" | "insufficient_permission")) => {
            eprintln!(
                "{} the run uses the saved key, because the exchange makes no session key for it: {}",
                style("note:").yellow().bold(),
                refusal.map(|r| r.message.as_str()).unwrap_or_default()
            );
        }
        _ => eprintln!(
            "{} the run uses the saved key, because the exchange made no session key: {e:#}",
            style("note:").yellow().bold()
        ),
    }
}

fn is_session_key_refusal(refusal: Option<&ApiError>) -> bool {
    refusal.is_some_and(|r| r.message.contains("session key cannot make"))
}

/// `2026-11-06 20:49` from unix seconds, with no date crate. A key name is
/// for a person who reads the key list, so minutes are enough.
fn chrono_free_timestamp(secs: u64) -> String {
    let days = secs / 86_400;
    let rem = secs % 86_400;
    // Civil-from-days, Howard Hinnant's algorithm.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        rem / 3_600,
        (rem % 3_600) / 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// An exchange that answers every request with `status` and `body`, and
    /// records the first line and the body of each request.
    async fn exchange(
        status: u16,
        body: &'static str,
    ) -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = vec![0u8; 8192];
                let n = socket.read(&mut request).await.unwrap_or(0);
                let _ = tx.send(String::from_utf8_lossy(&request[..n]).to_string());
                let reply = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        (origin, rx)
    }

    fn settings(base_url: &str, session_key: Option<bool>) -> Settings {
        let config = Config {
            api_key: Some("sk-liquid-parent".into()),
            base_url: Some(base_url.into()),
            session_key,
            ..Config::default()
        };
        Settings::resolve(config, "c".into(), |_| None)
    }

    #[tokio::test]
    async fn a_run_gets_a_session_key_and_ends_it() {
        let (origin, mut seen) = exchange(
            201,
            r#"{"key_id":"child","api_key":"sk-liquid-child-s","expires_at":"2026-11-07T00:00:00Z"}"#,
        )
        .await;
        let key = mint(&settings(&origin, None), "sk-liquid-parent", "opencode")
            .await
            .expect("a session key");
        assert_eq!(key.api_key(), "sk-liquid-child-s");
        let request = seen.recv().await.unwrap();
        assert!(
            request.starts_with("POST /v1/exchange/session-keys "),
            "{request}"
        );
        assert!(
            request.contains("authorization: Bearer sk-liquid-parent"),
            "{request}"
        );
        assert!(request.contains(r#""name":"arc opencode 2"#), "{request}");
        assert!(request.contains(r#""ttl_seconds":86400"#), "{request}");
        key.revoke().await;
        let request = seen.recv().await.unwrap();
        assert!(
            request.starts_with("DELETE /v1/exchange/session-keys/child "),
            "{request}"
        );
        assert!(
            request.contains("authorization: Bearer sk-liquid-parent"),
            "{request}"
        );
    }

    #[tokio::test]
    async fn a_refusal_or_an_older_exchange_leaves_the_saved_key_in_use() {
        for (status, body) in [
            (
                404,
                r#"{"error":{"code":"not_found","message":"no route"}}"#,
            ),
            (
                403,
                r#"{"error":{"code":"key_cannot_delegate","message":"the key has a spend limit"}}"#,
            ),
        ] {
            let (origin, _) = exchange(status, body).await;
            assert!(
                mint(&settings(&origin, None), "sk-liquid-parent", "codex")
                    .await
                    .is_none()
            );
        }
        assert!(
            mint(
                &settings("http://127.0.0.1:9", None),
                "sk-liquid-parent",
                "codex"
            )
            .await
            .is_none()
        );
    }

    #[tokio::test]
    async fn the_setting_turns_session_keys_off() {
        let (origin, mut seen) = exchange(201, "{}").await;
        assert!(
            mint(&settings(&origin, Some(false)), "sk-liquid-parent", "codex")
                .await
                .is_none()
        );
        assert!(seen.try_recv().is_err(), "no request was sent");
    }

    #[test]
    fn the_name_carries_the_minute() {
        assert_eq!(chrono_free_timestamp(0), "1970-01-01 00:00");
        assert_eq!(chrono_free_timestamp(1_793_991_849), "2026-11-06 19:04");
    }
}
