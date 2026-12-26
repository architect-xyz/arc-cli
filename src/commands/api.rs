//! `arc api`: one request to the exchange, with the key and the origin
//! added by this command.
//!
//! An agent that needs the REST API otherwise reads the key from its
//! environment and types a host. A typed host can be wrong, and the key then
//! goes to a stranger. This command takes a path and nothing else, so the key
//! can go to the exchange alone. The body passes through as the exchange sends
//! it, a stream included, so the output is the output of the exchange.

use crate::config::Settings;
use crate::harness::{Launch, VIA_HEADER, VIA_VALUE};
use anyhow::{Context, Result, bail};
use console::style;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use std::io::{Read, Write};
use std::time::Duration;

/// What `arc api` sends.
pub struct ApiRequest {
    pub method: String,
    pub path: String,
    /// The body. `@file` reads a file, and `@-` reads stdin.
    pub data: Option<String>,
    /// Multipart fields, `name=value` or `name=@file`.
    pub form: Vec<String>,
    /// Headers, `Name: value`.
    pub headers: Vec<String>,
    pub cap_usd: Option<f64>,
}

/// Sends the request and prints the reply to stdout. The exit code is 0 for a
/// 2xx reply, else 1, and the status of a refusal goes to stderr, so a script
/// can read the body and still see the refusal.
pub async fn api(settings: &Settings, request: ApiRequest) -> Result<i32> {
    let key = settings.require_key()?;
    let method: reqwest::Method = request
        .method
        .to_ascii_uppercase()
        .parse()
        .with_context(|| format!("`{}` is not an HTTP method", request.method))?;
    let path = check_path(&request.path)?;
    if request.data.is_some() && !request.form.is_empty() {
        bail!("give a body with -d or fields with -F, not both");
    }
    let launch = Launch {
        base_url: &settings.base_url,
        api_key: key,
        cap_usd: request.cap_usd.or(settings.config.cap_usd),
        ttft_ms: settings.config.ttft_ms,
        rules: settings.config.rules.as_deref(),
        ..Launch::default()
    };
    let mut headers = HeaderMap::new();
    headers.insert(VIA_HEADER, HeaderValue::from_static(VIA_VALUE));
    for (name, value) in launch.request_headers() {
        headers.insert(
            HeaderName::from_static(name),
            HeaderValue::from_str(&value).context("a purchase header is not plain text")?,
        );
    }
    for header in &request.headers {
        let (name, value) = header
            .split_once(':')
            .with_context(|| format!("`{header}` is not `Name: value`"))?;
        headers.insert(
            HeaderName::from_bytes(name.trim().as_bytes())
                .with_context(|| format!("`{name}` is not a header name"))?,
            HeaderValue::from_str(value.trim())
                .with_context(|| format!("the value of `{name}` is not plain text"))?,
        );
    }
    let body = match (&request.data, request.form.is_empty()) {
        (Some(data), _) => {
            if !headers.contains_key(CONTENT_TYPE) {
                headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
            }
            Some(read_data(data)?)
        }
        (None, false) => {
            let (content_type, body) = multipart(&request.form)?;
            headers.insert(
                CONTENT_TYPE,
                HeaderValue::from_str(&content_type).expect("a boundary is plain text"),
            );
            Some(body)
        }
        (None, true) => None,
    };
    let http = reqwest::Client::builder()
        .user_agent(concat!("arc-cli/", env!("CARGO_PKG_VERSION")))
        // A purchase can run for minutes. The limit is for a connection that
        // never answers, not for a slow answer.
        .connect_timeout(Duration::from_secs(20))
        .build()
        .context("cannot build the HTTP client")?;
    let mut call = http
        .request(method, format!("{}{path}", settings.base_url))
        .bearer_auth(key)
        .headers(headers);
    if let Some(body) = body {
        call = call.body(body);
    }
    let mut response = call.send().await.context("could not reach the exchange")?;
    let status = response.status();
    if !status.is_success() {
        eprintln!(
            "{} the exchange answered HTTP {}",
            style("arc api:").red().bold(),
            status.as_u16()
        );
    }
    let mut stdout = std::io::stdout().lock();
    let mut last = None;
    while let Some(chunk) = response.chunk().await.context("the reply ended early")? {
        stdout.write_all(&chunk)?;
        stdout.flush()?;
        last = chunk.last().copied();
    }
    if last.is_some_and(|byte| byte != b'\n') {
        stdout.write_all(b"\n")?;
    }
    Ok(if status.is_success() { 0 } else { 1 })
}

/// A path on the exchange: it starts with `/` and names no host. The host is
/// the point of the command, so a URL is refused and not read.
fn check_path(path: &str) -> Result<&str> {
    if path.contains("://") {
        bail!("give a path such as /v1/models, not a URL; the exchange is the host");
    }
    if !path.starts_with('/') {
        bail!("a path starts with `/`, such as /v1/models");
    }
    Ok(path)
}

/// The body that `-d` names: text, or `@file`, or `@-` for stdin.
fn read_data(data: &str) -> Result<Vec<u8>> {
    match data.strip_prefix('@') {
        Some("-") => {
            let mut body = vec![];
            std::io::stdin()
                .read_to_end(&mut body)
                .context("cannot read stdin")?;
            Ok(body)
        }
        Some(path) => std::fs::read(path).with_context(|| format!("cannot read {path}")),
        None => Ok(data.as_bytes().to_vec()),
    }
}

/// A `multipart/form-data` body from `name=value` and `name=@file` fields, as
/// `curl -F` reads them. Returns the content type with its boundary, and the
/// body.
fn multipart(fields: &[String]) -> Result<(String, Vec<u8>)> {
    let boundary = format!("liquid{}", uuid::Uuid::new_v4().simple());
    let mut body = vec![];
    for field in fields {
        let (name, value) = field
            .split_once('=')
            .with_context(|| format!("`{field}` is not `name=value`"))?;
        if name.is_empty() || name.contains(['"', '\r', '\n']) {
            bail!("`{name}` is not a field name");
        }
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        match value.strip_prefix('@') {
            Some(path) => {
                let file = std::path::Path::new(path);
                let filename = file
                    .file_name()
                    .and_then(|name| name.to_str())
                    .with_context(|| format!("`{path}` has no file name"))?
                    .replace('"', "");
                let content = std::fs::read(file).with_context(|| format!("cannot read {path}"))?;
                body.extend_from_slice(
                    format!(
                        "Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\n\
                         Content-Type: {}\r\n\r\n",
                        content_type_of(&filename)
                    )
                    .as_bytes(),
                );
                body.extend_from_slice(&content);
            }
            None => {
                body.extend_from_slice(
                    format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
                );
                body.extend_from_slice(value.as_bytes());
            }
        }
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok((format!("multipart/form-data; boundary={boundary}"), body))
}

/// The media type of a file, from its extension. The exchange reads the
/// bytes, so a type it does not know is not an error.
fn content_type_of(filename: &str) -> &'static str {
    let extension = filename
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "webm" => "audio/webm",
        "m4a" | "mp4" => "audio/mp4",
        "aac" => "audio/aac",
        "json" => "application/json",
        "txt" | "md" => "text/plain",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// An exchange that answers every request with `status` and `body`, and
    /// hands back each request as it arrived.
    async fn exchange(
        status: u16,
        body: &'static str,
    ) -> (String, tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = vec![0u8; 1 << 16];
                let n = socket.read(&mut request).await.unwrap_or(0);
                let _ = tx.send(request[..n].to_vec());
                let reply = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        (origin, rx)
    }

    fn settings(base_url: &str) -> Settings {
        let config = Config {
            api_key: Some("sk-liquid-k".into()),
            base_url: Some(base_url.into()),
            cap_usd: Some(0.25),
            ..Config::default()
        };
        Settings::resolve(config, "c".into(), |_| None)
    }

    fn request(method: &str, path: &str) -> ApiRequest {
        ApiRequest {
            method: method.into(),
            path: path.into(),
            data: None,
            form: vec![],
            headers: vec![],
            cap_usd: None,
        }
    }

    #[tokio::test]
    async fn the_key_the_origin_and_the_cap_are_added() {
        let (origin, mut seen) = exchange(200, r#"{"data":[]}"#).await;
        let code = api(&settings(&origin), request("get", "/v1/models?kind=text"))
            .await
            .unwrap();
        assert_eq!(code, 0);
        let sent = String::from_utf8(seen.recv().await.unwrap()).unwrap();
        assert!(sent.starts_with("GET /v1/models?kind=text "), "{sent}");
        assert!(sent.contains("authorization: Bearer sk-liquid-k"), "{sent}");
        assert!(sent.contains("x-architect-cap-usd: 0.25"), "{sent}");
        assert!(sent.contains("x-architect-via: arc-cli"), "{sent}");
        assert!(!sent.contains("x-architect-reasoning-fallback"), "{sent}");
    }

    #[tokio::test]
    async fn a_body_is_json_and_a_refusal_exits_with_one() {
        let (origin, mut seen) = exchange(400, r#"{"error":{"code":"x"}}"#).await;
        let code = api(
            &settings(&origin),
            ApiRequest {
                data: Some(r#"{"model":"m"}"#.into()),
                cap_usd: Some(1.0),
                ..request("POST", "/v1/chat/completions")
            },
        )
        .await
        .unwrap();
        assert_eq!(code, 1);
        let sent = String::from_utf8(seen.recv().await.unwrap()).unwrap();
        assert!(sent.contains("content-type: application/json"), "{sent}");
        assert!(sent.contains("x-architect-cap-usd: 1.00"), "{sent}");
        assert!(sent.ends_with(r#"{"model":"m"}"#), "{sent}");
    }

    #[tokio::test]
    async fn a_form_sends_a_file_as_multipart() {
        let dir = tempfile::tempdir().unwrap();
        let clip = dir.path().join("clip.wav");
        std::fs::write(&clip, b"RIFF....").unwrap();
        let (origin, mut seen) = exchange(200, "{}").await;
        let code = api(
            &settings(&origin),
            ApiRequest {
                form: vec![
                    format!("file=@{}", clip.display()),
                    "model=whisper-large-v3".into(),
                ],
                ..request("POST", "/v1/audio/transcriptions")
            },
        )
        .await
        .unwrap();
        assert_eq!(code, 0);
        let sent = String::from_utf8_lossy(&seen.recv().await.unwrap()).to_string();
        assert!(
            sent.contains("content-type: multipart/form-data; boundary=liquid"),
            "{sent}"
        );
        assert!(
            sent.contains("Content-Disposition: form-data; name=\"file\"; filename=\"clip.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFF...."),
            "{sent}"
        );
        assert!(
            sent.contains("name=\"model\"\r\n\r\nwhisper-large-v3\r\n"),
            "{sent}"
        );
    }

    #[tokio::test]
    async fn a_url_or_a_bare_path_is_refused_before_any_request() {
        for path in ["https://evil.test/v1/models", "v1/models"] {
            let e = api(&settings("http://127.0.0.1:9"), request("GET", path))
                .await
                .unwrap_err()
                .to_string();
            assert!(e.contains("/v1/models"), "{e}");
        }
    }
}
