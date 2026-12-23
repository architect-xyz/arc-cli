//! The records that the account gateway and the exchange send and receive.

use super::Scope;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

/// The reply to the start of a device login.
#[derive(Debug, Clone, Deserialize)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_path: String,
    pub expires_in: u64,
    pub interval: u64,
}

impl DeviceCode {
    /// The address to open. It carries the code, so the person need not type it.
    pub fn verification_url(&self, app_url: &str) -> String {
        format!(
            "{}{}?code={}",
            app_url.trim_end_matches('/'),
            self.verification_path,
            self.user_code
        )
    }
}

/// A token the person approved. Shown once.
#[derive(Clone, Deserialize)]
pub struct AccessToken {
    pub access_token: String,
    pub scopes: Vec<Scope>,
    pub workspace: String,
    /// RFC 3339.
    pub expires_at: String,
}

impl AccessToken {
    /// Days from now until `expires_at`, to the nearest day and at least one.
    /// `None` when the field is not parseable or already in the past. An
    /// approval lasts whole days, so the key that the CLI makes for a coding
    /// agent ends within minutes of the approval, and a clock difference under
    /// 12 hours changes nothing.
    pub fn days_until_expiry(&self) -> Option<u32> {
        let at = chrono::DateTime::parse_from_rfc3339(&self.expires_at).ok()?;
        let remaining = at.with_timezone(&chrono::Utc) - chrono::Utc::now();
        if remaining <= chrono::Duration::zero() {
            return None;
        }
        u32::try_from((remaining + chrono::Duration::hours(12)).num_days().max(1)).ok()
    }
}

// A derived `Debug` would print the secret in a log.
impl std::fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccessToken")
            .field("scopes", &self.scopes)
            .field("workspace", &self.workspace)
            .finish_non_exhaustive()
    }
}

/// How the account gateway names the workspace of a token.
#[derive(Debug, Clone, Deserialize)]
pub struct WorkspaceName {
    pub name: String,
    #[serde(default)]
    pub is_organization: bool,
    /// The organization whose balance the workspace spends.
    pub parent_name: Option<String>,
}

/// The part of `/v1/exchange/limits` that the CLI reads. `workspace` is
/// `None` when the exchange does not send it, and the CLI then does not
/// check the workspace of the key.
#[derive(Debug, Clone, Deserialize)]
pub struct KeyLimits {
    pub workspace: Option<String>,
}

/// A session key, as `POST /v1/exchange/session-keys` issues it. The secret is
/// shown here and nowhere else.
#[derive(Clone, Deserialize)]
pub struct SessionKey {
    pub key_id: String,
    pub api_key: String,
    /// When the exchange ends the key, RFC 3339.
    pub expires_at: String,
}

impl std::fmt::Debug for SessionKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionKey")
            .field("key_id", &self.key_id)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub enum DevicePoll {
    Pending,
    SlowDown,
    Granted(AccessToken),
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Key {
    pub key_id: String,
    pub name: String,
    pub created_at: String,
    pub revoked_at: Option<String>,
    pub last_used_at: Option<String>,
    pub expires_at: Option<String>,
    pub spend_limit_usd: Option<f64>,
    pub spend_limit_period: Option<String>,
    #[serde(default)]
    pub jobs: i64,
    #[serde(default)]
    pub spend_usd: f64,
    #[serde(default)]
    pub permissions: Permissions,
}

/// A spend limit of a guardrail.
#[derive(Debug, Clone, Deserialize)]
pub struct GuardrailBudget {
    pub amount_usd: f64,
    pub period: String,
}

/// A policy that an owner or an admin set. It only removes choices.
#[derive(Debug, Clone, Deserialize)]
pub struct Guardrail {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// The limits on offers, as saved: an `exchange` block without a basket.
    #[serde(default)]
    pub rules: serde_json::Value,
    /// What the router looks for in the text of a call.
    #[serde(default)]
    pub content: serde_json::Value,
    /// Rate limits.
    #[serde(default)]
    pub limits: serde_json::Value,
    #[serde(default)]
    pub budget: Option<GuardrailBudget>,
    #[serde(default)]
    pub end_user_budget: Option<GuardrailBudget>,
    #[serde(default)]
    pub workspace_budget: Option<GuardrailBudget>,
    /// The default guardrail of the workspace.
    #[serde(default)]
    pub is_default: bool,
    /// Covers every key of the workspace, including keys made later.
    #[serde(default)]
    pub all_keys: bool,
}

/// The guardrail that one key has, besides the ones that cover every key.
#[derive(Debug, Clone, Deserialize)]
pub struct KeyAssignment {
    pub key_id: String,
    pub guardrail_id: String,
}

/// The reply of `/v1/workspaces/{slug}/guardrails`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct GuardrailList {
    pub guardrails: Vec<Guardrail>,
    /// The default guardrail of the organization above the workspace.
    #[serde(default)]
    pub inherited: Option<Guardrail>,
    #[serde(default)]
    pub key_assignments: Vec<KeyAssignment>,
}

/// The money of the workspace, in USD.
#[derive(Debug, Deserialize, Serialize)]
pub struct Balance {
    pub deposited: f64,
    pub credited: f64,
    pub withdrawn: f64,
    pub held: f64,
    pub spent: f64,
    pub available: f64,
    /// Demonstration money. Absent when the gateway does not say.
    #[serde(default)]
    pub paper: Option<bool>,
}

/// What the workspace spent in a window of UTC days, in USD.
#[derive(Debug, Deserialize, Serialize)]
pub struct Usage {
    pub window_days: u32,
    pub since: String,
    pub jobs: i64,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub charged_usd: f64,
    pub models: Vec<ModelUsage>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ModelUsage {
    pub model: String,
    pub jobs: i64,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub charged_usd: f64,
}

/// One receipt from `/v1/exchange/receipts`, as the list shows it.
#[derive(Debug, Deserialize, Serialize)]
pub struct JobSummary {
    pub job_id: String,
    pub created_at: String,
    #[serde(default)]
    pub settled_at: Option<String>,
    pub outcome: String,
    pub buyer_charge_usd: f64,
    #[serde(default)]
    pub requested_model: Option<String>,
    #[serde(default)]
    pub addressing: Option<JobAddressing>,
    #[serde(default)]
    pub provider_slug: Option<String>,
    #[serde(default)]
    pub meters: Meters,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Meters {
    pub uncached_input: u64,
    pub cache_read: u64,
    pub cache_write_short: u64,
    pub cache_write_long: u64,
    pub generation: u64,
}

impl Meters {
    pub fn tokens_in(&self) -> u64 {
        self.uncached_input + self.cache_read + self.cache_write_short + self.cache_write_long
    }
}

impl JobSummary {
    pub fn model(&self) -> &str {
        self.addressing
            .as_ref()
            .map(|a| a.served_model.as_str())
            .or(self.requested_model.as_deref())
            .unwrap_or("-")
    }
}

/// One page of receipts, newest first. `next_cursor` is absent on the last page.
#[derive(Debug, Deserialize)]
pub struct JobPage {
    pub receipts: Vec<JobSummary>,
    #[serde(default)]
    pub next_cursor: Option<String>,
}

/// The `exchange` block of `/v1/exchange/jobs/{id}`: the parts that
/// `arc job` prints. `--json` prints the whole reply.
#[derive(Debug, Deserialize)]
pub struct JobDetail {
    pub job_id: String,
    pub provider_slug: Option<String>,
    pub status: String,
    pub created_at: String,
    pub settled_at: Option<String>,
    pub charge: JobCharge,
    pub usage: JobUsage,
    pub timing: JobTiming,
    pub addressing: Option<JobAddressing>,
    pub finish_reason: Option<String>,
    pub failure: Option<JobFailure>,
}

#[derive(Debug, Deserialize)]
pub struct JobCharge {
    pub cap_usd: f64,
    pub estimated_usd: f64,
    pub fee_usd: f64,
    pub credits_usd: f64,
    pub total_usd: f64,
}

#[derive(Debug, Deserialize)]
pub struct JobUsage {
    pub tokens_in: u64,
    pub tokens_cached: u64,
    pub tokens_out: u64,
    pub reasoning_tokens: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct JobTiming {
    pub ttft_ms: Option<u64>,
    pub completion_ms: Option<u64>,
    pub service: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct JobAddressing {
    pub requested: String,
    pub served_model: String,
}

#[derive(Debug, Deserialize)]
pub struct JobFailure {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct Permissions {
    #[serde(default)]
    pub can_list: bool,
    #[serde(default)]
    pub can_read: bool,
    #[serde(default)]
    pub can_write: bool,
}

impl Permissions {
    /// The scope name that the console shows.
    pub fn label(&self) -> &'static str {
        if self.can_write {
            "spend"
        } else if self.can_read {
            "read"
        } else {
            "list"
        }
    }
}

/// What an API key may do. `spend` places jobs, `read` reads the account, and
/// `list` reads the market.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum KeyScope {
    /// Places jobs
    Spend,
    /// Reads the account: receipts and balance
    Read,
    /// Reads the market
    List,
}

/// How often a spend limit resets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Period {
    Day,
    Week,
    Month,
}

/// A project of the workspace, as the account gateway lists it.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ProjectSummary {
    pub slug: String,
    pub name: String,
    /// The cost tags that the project claims, the first one first.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// What `arc project init` asks for when it makes a project.
#[derive(Debug, Serialize)]
pub struct NewProject<'a> {
    pub name: &'a str,
    pub slug: &'a str,
    pub cost_tag: &'a str,
}

/// What `arc keys create` asks for.
#[derive(Debug, Serialize)]
pub struct NewKey<'a> {
    pub name: &'a str,
    pub scope: KeyScope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_in_days: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spend_limit_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spend_limit_period: Option<Period>,
    /// A preset that limits what the key can buy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset_constraint_slug: Option<&'a str>,
}

/// A key as issued. The secret is shown here and nowhere else.
#[derive(Clone, Deserialize)]
pub struct IssuedKey {
    pub key_id: String,
    pub api_key: String,
}

impl std::fmt::Debug for IssuedKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IssuedKey")
            .field("key_id", &self.key_id)
            .finish_non_exhaustive()
    }
}

/// One prompt of an upload.
#[derive(Debug, Clone, Serialize)]
pub struct PromptUpload<'a> {
    pub id: &'a str,
    pub job_id: &'a str,
    pub model: Option<&'a str>,
    pub text: &'a str,
    pub public: bool,
    /// Unix seconds.
    pub recorded_at: u64,
    pub requests: u32,
    pub tool_calls: u32,
    pub active_secs: u64,
    pub session: Option<&'a str>,
    pub tool: Option<&'a str>,
}

/// What the exchange did with an upload.
#[derive(Debug, Clone, Deserialize)]
pub struct PromptUploadReply {
    pub stored: Vec<String>,
    pub skipped: Vec<PromptSkipped>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PromptSkipped {
    pub id: String,
    /// `stored`: an earlier upload has it. `unknown_job`: the job does not
    /// belong to the project.
    pub reason: String,
}

/// The state of a resting order, as `/v1/orders` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum OrderStatus {
    /// Waits for an offer at or below the cap
    Resting,
    /// Runs on an offer
    InProgress,
    Completed,
    Failed,
    Cancelled,
    Expired,
    /// A state that this version of `arc` does not know.
    #[serde(other)]
    #[value(skip)]
    Unknown,
}

impl OrderStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Resting => "resting",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Expired => "expired",
            Self::Unknown => "unknown",
        }
    }
}

/// A resting order: a chat request that waits for a price. Times are unix
/// seconds and amounts are nano-USD.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Order {
    pub id: String,
    pub status: OrderStatus,
    pub model: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub cap_nanos: i64,
    /// The lowest firm cap of the offers for the model, or `None` when no
    /// offer serves it.
    pub lowest_cap_nanos: Option<i64>,
    pub job_id: Option<String>,
    #[serde(default)]
    pub attempts: u32,
    pub ended_at: Option<i64>,
    pub end: Option<OrderEnd>,
    /// The answer, in the shape of a chat completion.
    pub result: Option<serde_json::Value>,
    pub result_expires_at: Option<i64>,
    pub result_deleted_at: Option<i64>,
}

impl Order {
    /// The text of the first choice of the answer.
    pub fn answer(&self) -> Option<&str> {
        self.result
            .as_ref()?
            .pointer("/choices/0/message/content")?
            .as_str()
    }

    /// Whether the lowest firm cap is at or below the cap of the order. `None`
    /// when no offer serves the model.
    pub fn cap_crosses(&self) -> Option<bool> {
        self.lowest_cap_nanos.map(|lowest| lowest <= self.cap_nanos)
    }
}

/// Why an order ended with no answer.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct OrderEnd {
    pub code: String,
}

/// One page of orders, newest first. `next_cursor` is absent on the last page.
#[derive(Debug, Deserialize)]
pub struct OrderPage {
    pub data: Vec<Order>,
    #[serde(default)]
    pub next_cursor: Option<String>,
}

/// The id of an order: `ord_`, then letters or digits. The id goes into a
/// path, so `arc` refuses other text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderId(String);

impl std::str::FromStr for OrderId {
    type Err = anyhow::Error;

    fn from_str(raw: &str) -> Result<Self> {
        let id = raw.trim();
        ensure!(
            id.strip_prefix("ord_").is_some_and(
                |rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric())
            ),
            "`{raw}` is not an order id, such as ord_1a2b3c"
        );
        Ok(Self(id.to_string()))
    }
}

impl std::fmt::Display for OrderId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
