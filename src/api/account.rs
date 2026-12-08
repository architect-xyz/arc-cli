//! The client of the account gateway. A CLI token authenticates every call but
//! the device flow that issues it.

use super::types::*;
use super::{ApiError, Scope, normalize_origin, refusal, send};
use anyhow::{Context, Result, bail};
use serde::de::DeserializeOwned;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Account {
    http: reqwest::Client,
    origin: String,
    workspace: Option<String>,
}

impl Account {
    pub fn new(origin: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("arc-cli/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(20))
            .build()
            .context("cannot build the HTTP client")?;
        Ok(Self {
            http,
            origin: normalize_origin(origin)?,
            workspace: None,
        })
    }

    /// Names the workspace for the calls that read or change it. The path of
    /// each of those calls holds the workspace slug.
    pub fn in_workspace(mut self, slug: &str) -> Self {
        self.workspace = Some(slug.to_string());
        self
    }

    /// The path of a workspace resource. A token saved by an older `arc`
    /// has no slug, and the CLI does not guess one.
    fn workspace_path(&self, rest: &str) -> Result<String> {
        let Some(slug) = self.workspace.as_deref().filter(|s| !s.is_empty()) else {
            bail!("the saved sign-in has no workspace: run `arc login` again");
        };
        Ok(format!("/v1/workspaces/{slug}{rest}"))
    }

    pub async fn start_device_login(&self, scopes: &[Scope]) -> Result<DeviceCode> {
        let body = serde_json::json!({ "client_name": "arc-cli", "scopes": scopes });
        self.send(self.http.post(self.url("/v1/cli/device")).json(&body))
            .await
    }

    /// A refusal that ends the request (`access_denied`, `expired_token`)
    /// comes back as an [`ApiError`] with that code.
    pub async fn poll_device_login(&self, device_code: &str) -> Result<DevicePoll> {
        let body = serde_json::json!({ "device_code": device_code });
        match self
            .send(self.http.post(self.url("/v1/cli/token")).json(&body))
            .await
        {
            Ok(token) => Ok(DevicePoll::Granted(token)),
            Err(e) => match e.downcast_ref::<ApiError>().map(|e| e.code.as_str()) {
                Some("authorization_pending") => Ok(DevicePoll::Pending),
                Some("slow_down") => Ok(DevicePoll::SlowDown),
                _ => Err(e),
            },
        }
    }

    pub async fn list_keys(&self, token: &str) -> Result<Vec<Key>> {
        let url = self.url(&self.workspace_path("/keys")?);
        self.send(self.http.get(url).bearer_auth(token)).await
    }

    pub async fn list_projects(&self, token: &str) -> Result<Vec<ProjectSummary>> {
        let url = self.url(&self.workspace_path("/projects")?);
        self.send(self.http.get(url).bearer_auth(token)).await
    }

    pub async fn create_project(
        &self,
        token: &str,
        project: &NewProject<'_>,
    ) -> Result<ProjectSummary> {
        let url = self.url(&self.workspace_path("/projects")?);
        self.send(self.http.post(url).bearer_auth(token).json(project))
            .await
    }

    pub async fn guardrails(&self, token: &str) -> Result<GuardrailList> {
        let url = self.url(&self.workspace_path("/guardrails")?);
        self.send(self.http.get(url).bearer_auth(token)).await
    }

    pub async fn workspace_name(&self, token: &str) -> Result<WorkspaceName> {
        let url = self.url(&self.workspace_path("/name")?);
        self.send(self.http.get(url).bearer_auth(token)).await
    }

    pub async fn balance(&self, token: &str) -> Result<Balance> {
        let url = self.url(&self.workspace_path("/balance")?);
        self.send(self.http.get(url).bearer_auth(token)).await
    }

    pub async fn usage(&self, token: &str, days: u32) -> Result<Usage> {
        let url = self.url(&self.workspace_path("/usage")?);
        self.send(
            self.http
                .get(url)
                .query(&[("window_days", days)])
                .bearer_auth(token),
        )
        .await
    }

    /// Sets the shared CLI settings of a draft project. An empty text removes
    /// them. The token needs the `write` scope.
    pub async fn publish_cli_settings(&self, token: &str, project: &str, text: &str) -> Result<()> {
        let url = self.url(&self.workspace_path(&format!("/projects/{project}/cli-settings"))?);
        let body = serde_json::json!({ "cli_settings": text });
        self.send::<serde_json::Value>(self.http.put(url).bearer_auth(token).json(&body))
            .await
            .map(drop)
    }

    /// Records the consent for a version of the notice. An upload needs it.
    pub async fn give_prompt_consent(&self, token: &str, project: &str, notice: u32) -> Result<()> {
        let url = self.url(&self.workspace_path(&format!("/projects/{project}/prompts/consent"))?);
        let body = serde_json::json!({ "notice": notice });
        self.send::<serde_json::Value>(self.http.put(url).bearer_auth(token).json(&body))
            .await
            .map(drop)
    }

    /// Sends up to 50 prompts that the builder kept.
    pub async fn upload_prompts(
        &self,
        token: &str,
        project: &str,
        notice: u32,
        prompts: &[PromptUpload<'_>],
    ) -> Result<PromptUploadReply> {
        let url = self.url(&self.workspace_path(&format!("/projects/{project}/prompts"))?);
        let body = serde_json::json!({ "notice": notice, "prompts": prompts });
        self.send(self.http.post(url).bearer_auth(token).json(&body))
            .await
    }

    pub async fn issue_key(&self, token: &str, key: &NewKey<'_>) -> Result<IssuedKey> {
        let url = self.url(&self.workspace_path("/keys")?);
        self.send(self.http.post(url).bearer_auth(token).json(key))
            .await
    }

    pub async fn revoke_key(&self, token: &str, key_id: &str) -> Result<()> {
        let url = self.url(&self.workspace_path(&format!("/keys/{key_id}"))?);
        let response = self
            .http
            .delete(url)
            .bearer_auth(token)
            .send()
            .await
            .context("could not reach the account gateway")?;
        if response.status().is_success() {
            return Ok(());
        }
        Err(refusal(response).await)
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.origin)
    }

    async fn send<T: DeserializeOwned>(&self, request: reqwest::RequestBuilder) -> Result<T> {
        send(request, "the account gateway").await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn publishing_settings_without_a_workspace_asks_for_a_new_login() {
        let account = Account::new("http://localhost:8081").unwrap();
        let e = account
            .publish_cli_settings("t", "corelight", "rank = \"fast\"")
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("arc login"), "{e}");
    }

    #[tokio::test]
    async fn a_sign_in_with_no_workspace_asks_for_a_new_login() {
        let account = Account::new("http://localhost:8081").unwrap();
        let e = account.list_keys("t").await.unwrap_err().to_string();
        assert!(e.contains("arc login"), "{e}");
    }
}
