//! The recording proxy.
//!
//! The proxy listens on a loopback port. A coding tool sends its calls to it,
//! and the proxy sends each call to the exchange with the same method, path,
//! headers and body. It streams the answer back unchanged. It reads only the
//! request body, and only to find the prompt that the person typed.
//!
//! The proxy never breaks a call. If the proxy cannot read a body or cannot
//! save a prompt, the call goes through and the proxy keeps the failure for
//! the summary. It does not print while the tool owns the terminal.

use super::extract::{self, Prompt};
use super::store::{Entry, Store};
use crate::session::now_secs;
use anyhow::{Context, Result};
use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, Method, StatusCode, header},
    response::Response,
};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

/// The largest request body that the proxy reads. A larger body is refused.
const MAX_BODY: usize = 256 * 1024 * 1024;

/// The response header that names the job of a call.
const JOB_HEADER: &str = "x-architect-job-id";

/// What a recording run did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// New prompts that entered the queue.
    pub recorded: usize,
    /// Of those, the prompts that the secret scan flagged.
    pub held: usize,
    /// The first failure to save a prompt, if there was one.
    pub failure: Option<String>,
}

struct Shared {
    upstream: String,
    client: reqwest::Client,
    store: Store,
    tool: Option<String>,
    session: String,
    write: Mutex<()>,
    recorded: AtomicUsize,
    held: AtomicUsize,
    failure: Mutex<Option<String>>,
}

pub struct Recorder {
    addr: SocketAddr,
    shared: Arc<Shared>,
    stop: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
}

impl Recorder {
    /// Starts a proxy to `upstream`, the exchange origin with no `/v1`, on a
    /// free loopback port.
    pub async fn start(upstream: &str, store: Store, tool: Option<&str>) -> Result<Self> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .context("cannot build the HTTP client")?;
        let shared = Arc::new(Shared {
            upstream: upstream.trim_end_matches('/').to_string(),
            client,
            store,
            tool: tool.map(str::to_string),
            session: uuid::Uuid::new_v4().simple().to_string()[..8].to_string(),
            write: Mutex::new(()),
            recorded: AtomicUsize::new(0),
            held: AtomicUsize::new(0),
            failure: Mutex::new(None),
        });
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .context("cannot open a loopback port")?;
        let addr = listener.local_addr()?;
        let app = Router::new()
            .fallback(forward)
            .with_state(Arc::clone(&shared));
        let (stop, stopped) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = stopped.await;
                })
                .await;
        });
        Ok(Self {
            addr,
            shared,
            stop: Some(stop),
            task: Some(task),
        })
    }

    /// The origin that the tool uses in place of the exchange.
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Stops the proxy and reports what it recorded.
    pub async fn finish(mut self) -> Summary {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(task) = self.task.take() {
            let abort = task.abort_handle();
            if tokio::time::timeout(Duration::from_secs(2), task)
                .await
                .is_err()
            {
                abort.abort();
            }
        }
        Summary {
            recorded: self.shared.recorded.load(Ordering::Relaxed),
            held: self.shared.held.load(Ordering::Relaxed),
            failure: self.shared.failure.lock().ok().and_then(|f| f.clone()),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

fn plain(status: StatusCode, text: String) -> Response {
    let mut response = Response::new(Body::from(text));
    *response.status_mut() = status;
    response
}

/// The headers that belong to one connection, not to the message.
fn is_hop_by_hop(name: &HeaderName) -> bool {
    matches!(
        name.as_str(),
        "connection"
            | "keep-alive"
            | "proxy-connection"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    )
}

async fn forward(State(shared): State<Arc<Shared>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    if parts.headers.contains_key(header::UPGRADE) {
        // The proxy forwards plain HTTP only. A tool falls back to HTTP.
        return plain(
            StatusCode::NOT_IMPLEMENTED,
            "`arc record` does not forward an upgraded connection".to_string(),
        );
    }
    let Ok(bytes) = axum::body::to_bytes(body, MAX_BODY).await else {
        return plain(
            StatusCode::PAYLOAD_TOO_LARGE,
            "the request is too large for `arc record`".to_string(),
        );
    };
    let prompt = (parts.method == Method::POST && extract::is_prompt_path(parts.uri.path()))
        .then(|| extract::user_prompt(&bytes))
        .flatten();

    let mut headers = HeaderMap::new();
    for (name, value) in &parts.headers {
        if !is_hop_by_hop(name) && name != header::HOST && name != header::CONTENT_LENGTH {
            headers.append(name.clone(), value.clone());
        }
    }
    let target = parts.uri.path_and_query().map_or("/", |p| p.as_str());
    let sent = shared
        .client
        .request(parts.method, format!("{}{target}", shared.upstream))
        .headers(headers)
        .body(bytes)
        .send()
        .await;
    let answer = match sent {
        Ok(answer) => answer,
        Err(e) => {
            return plain(
                StatusCode::BAD_GATEWAY,
                format!("`arc record` could not reach the exchange: {e}"),
            );
        }
    };

    let job = answer
        .headers()
        .get(JOB_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    if let (Some(prompt), Some(job), true) = (prompt, job, answer.status().is_success()) {
        record(&shared, prompt, job);
    }

    let mut response = Response::builder().status(answer.status());
    for (name, value) in answer.headers() {
        if !is_hop_by_hop(name) {
            response = response.header(name, value);
        }
    }
    response
        .body(Body::from_stream(answer.bytes_stream()))
        .unwrap_or_else(|e| plain(StatusCode::BAD_GATEWAY, format!("bad answer: {e}")))
}

/// Saves a prompt. A failure goes in the summary and never to the caller.
fn record(shared: &Shared, prompt: Prompt, job_id: String) {
    let mut entry = Entry::new(
        prompt.text,
        prompt.truncated,
        prompt.model,
        job_id,
        now_secs(),
    );
    entry.activity.tool_calls = prompt.tool_results;
    entry.activity.session = Some(shared.session.clone());
    entry.activity.tool = shared.tool.clone();
    let _one_writer = shared.write.lock().unwrap_or_else(|e| e.into_inner());
    match shared.store.add(&entry) {
        Ok(true) => {
            shared.recorded.fetch_add(1, Ordering::Relaxed);
            if entry.is_held() {
                shared.held.fetch_add(1, Ordering::Relaxed);
            }
        }
        Ok(false) => {}
        Err(e) => {
            if let Ok(mut failure) = shared.failure.lock() {
                failure.get_or_insert_with(|| format!("{e:#}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::{get, post};
    use futures_util::stream;
    use serde_json::json;
    use std::convert::Infallible;

    /// An exchange that answers with a job id and a streamed body.
    async fn exchange() -> String {
        async fn messages(request: Request) -> Response {
            let key = request
                .headers()
                .get("x-api-key")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("none")
                .to_string();
            let chunks = [format!("data: key={key}\n\n"), "data: done\n\n".to_string()];
            let body = Body::from_stream(stream::iter(chunks.into_iter().map(Ok::<_, Infallible>)));
            Response::builder()
                .header("x-architect-job-id", "job-42")
                .header("content-type", "text/event-stream")
                .body(body)
                .unwrap()
        }
        async fn models() -> &'static str {
            "[]"
        }
        async fn refuse() -> (StatusCode, [(&'static str, &'static str); 1], &'static str) {
            (
                StatusCode::PAYMENT_REQUIRED,
                [("x-architect-job-id", "job-no")],
                "no funds",
            )
        }
        let app = Router::new()
            .route("/v1/messages", post(messages))
            .route("/v1/models", get(models))
            .route("/v1/chat/completions", post(refuse));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path().join("q"));
        (dir, store)
    }

    fn typed(text: &str) -> serde_json::Value {
        json!({"model": "opus", "messages": [{"role": "user", "content": text}]})
    }

    async fn post_json(url: &str, path: &str, body: &serde_json::Value) -> reqwest::Response {
        reqwest::Client::new()
            .post(format!("{url}{path}"))
            .header("x-api-key", "sk-test")
            .json(body)
            .send()
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_call_goes_through_unchanged_and_its_prompt_is_queued() {
        let upstream = exchange().await;
        let (_dir, store) = store();
        let queue = Store::at(store.dir().to_path_buf());
        let recorder = Recorder::start(&upstream, store, Some("claude"))
            .await
            .unwrap();
        let answer = post_json(&recorder.url(), "/v1/messages", &typed("add a boss")).await;
        assert_eq!(answer.status(), 200);
        assert_eq!(answer.headers()["x-architect-job-id"], "job-42");
        assert_eq!(
            answer.text().await.unwrap(),
            "data: key=sk-test\n\ndata: done\n\n"
        );
        let summary = recorder.finish().await;
        assert_eq!(
            summary,
            Summary {
                recorded: 1,
                held: 0,
                failure: None
            }
        );
        let entries = queue.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].text, "add a boss");
        assert_eq!(entries[0].job_id, "job-42");
        assert_eq!(entries[0].model.as_deref(), Some("opus"));
    }

    #[tokio::test]
    async fn the_same_prompt_is_queued_once() {
        let upstream = exchange().await;
        let (_dir, store) = store();
        let recorder = Recorder::start(&upstream, store, Some("claude"))
            .await
            .unwrap();
        for _ in 0..3 {
            post_json(&recorder.url(), "/v1/messages", &typed("add a boss")).await;
        }
        assert_eq!(recorder.finish().await.recorded, 1);
    }

    #[tokio::test]
    async fn a_tool_result_and_other_paths_record_nothing() {
        let upstream = exchange().await;
        let (_dir, store) = store();
        let recorder = Recorder::start(&upstream, store, Some("claude"))
            .await
            .unwrap();
        let result = json!({"messages": [{"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "t", "content": "file body"}]}]});
        post_json(&recorder.url(), "/v1/messages", &result).await;
        let models = reqwest::get(format!("{}/v1/models", recorder.url()))
            .await
            .unwrap();
        assert_eq!(models.text().await.unwrap(), "[]");
        assert_eq!(recorder.finish().await, Summary::default());
    }

    #[tokio::test]
    async fn a_refused_call_has_no_receipt_so_it_is_not_queued() {
        let upstream = exchange().await;
        let (_dir, store) = store();
        let recorder = Recorder::start(&upstream, store, Some("claude"))
            .await
            .unwrap();
        let answer = post_json(
            &recorder.url(),
            "/v1/chat/completions",
            &typed("hello there"),
        )
        .await;
        assert_eq!(answer.status(), 402);
        assert_eq!(answer.text().await.unwrap(), "no funds");
        assert_eq!(recorder.finish().await.recorded, 0);
    }

    #[tokio::test]
    async fn a_prompt_with_a_secret_is_counted_as_held() {
        let upstream = exchange().await;
        let (_dir, store) = store();
        let recorder = Recorder::start(&upstream, store, Some("claude"))
            .await
            .unwrap();
        post_json(
            &recorder.url(),
            "/v1/messages",
            &typed("use sk-liquid-abcdef0123456789abcd"),
        )
        .await;
        let summary = recorder.finish().await;
        assert_eq!((summary.recorded, summary.held), (1, 1));
    }

    #[tokio::test]
    async fn a_store_that_fails_never_breaks_the_call() {
        let upstream = exchange().await;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("not-a-folder");
        std::fs::write(&file, "x").unwrap();
        let recorder = Recorder::start(&upstream, Store::at(file.join("q")), None)
            .await
            .unwrap();
        let answer = post_json(&recorder.url(), "/v1/messages", &typed("add a boss")).await;
        assert_eq!(answer.status(), 200);
        assert_eq!(
            answer.text().await.unwrap(),
            "data: key=sk-test\n\ndata: done\n\n"
        );
        let summary = recorder.finish().await;
        assert_eq!(summary.recorded, 0);
        assert!(summary.failure.is_some());
    }

    #[tokio::test]
    async fn an_upgrade_is_refused_so_that_a_tool_falls_back_to_http() {
        let upstream = exchange().await;
        let (_dir, store) = store();
        let recorder = Recorder::start(&upstream, store, Some("claude"))
            .await
            .unwrap();
        let answer = reqwest::Client::new()
            .get(format!("{}/v1/models", recorder.url()))
            .header("connection", "upgrade")
            .header("upgrade", "websocket")
            .send()
            .await
            .unwrap();
        assert_eq!(answer.status(), 501);
        assert_eq!(recorder.finish().await, Summary::default());
    }

    #[tokio::test]
    async fn an_exchange_that_is_down_is_a_bad_gateway() {
        let (_dir, store) = store();
        let recorder = Recorder::start("http://127.0.0.1:9", store, None)
            .await
            .unwrap();
        let answer = post_json(&recorder.url(), "/v1/messages", &typed("hello there")).await;
        assert_eq!(answer.status(), 502);
        assert_eq!(recorder.finish().await.recorded, 0);
    }
}
