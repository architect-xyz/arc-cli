//! What both menus share about coding-agent sessions: which tools are
//! installed, the last session, and the receipt of a session that ended.
pub(crate) mod key;

use crate::api::{Exchange, JobSummary};
use crate::config::{Config, LastSession, Settings};
use crate::harness::{self, Tool};
use crate::ui::usd;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Whether the tool's program is on `PATH`. A tool without a program is not
/// started by `arc`, so it counts as not installed.
pub fn installed(tool: &Tool) -> bool {
    let Some(program) = tool.program else {
        return false;
    };
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| is_executable(&dir.join(program)))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file() || path.with_extension("exe").is_file()
}

/// The tools that `arc` can start, the installed ones first.
pub fn startable() -> Vec<(&'static Tool, bool)> {
    let mut tools: Vec<_> = harness::all()
        .iter()
        .filter(|t| t.kind.is_startable())
        .copied()
        .map(|t| (t, installed(t)))
        .collect();
    tools.sort_by_key(|(_, installed)| !installed);
    tools
}

/// What the exchange settled during a session.
#[derive(Debug, Default, PartialEq)]
pub struct Receipt {
    pub requests: u64,
    pub charged_usd: f64,
    pub largest_usd: f64,
    /// The models that served the requests, most first.
    pub served: Vec<(String, u64)>,
}

impl Receipt {
    pub fn from_jobs(jobs: &[JobSummary]) -> Self {
        let mut receipt = Self::default();
        let mut served: BTreeMap<String, u64> = BTreeMap::new();
        for job in jobs.iter().filter(|j| j.outcome == "settled") {
            receipt.requests += 1;
            receipt.charged_usd += job.buyer_charge_usd;
            receipt.largest_usd = receipt.largest_usd.max(job.buyer_charge_usd);
            *served.entry(job.model().to_string()).or_default() += 1;
        }
        let mut served: Vec<_> = served.into_iter().collect();
        served.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        receipt.served = served;
        receipt
    }

    /// The lines to print under the tool's last output.
    pub fn lines(&self, cap_usd: Option<f64>) -> Vec<String> {
        let plural = if self.requests == 1 { "" } else { "s" };
        let mut head = format!(
            "{} request{plural}, {} charged",
            self.requests,
            usd(self.charged_usd)
        );
        if let Some(cap) = cap_usd {
            head.push_str(&format!(
                ", largest {} of the {} cap",
                usd(self.largest_usd),
                usd(cap)
            ));
        }
        let mut lines = vec![head];
        if !self.served.is_empty() {
            let models: Vec<String> = self
                .served
                .iter()
                .take(3)
                .map(|(model, n)| format!("{model} ×{n}"))
                .collect();
            lines.push(format!("served by {}", models.join(", ")));
        }
        lines
    }
}

/// The largest page of receipts that the exchange gives.
const RECEIPT_PAGE: u32 = 500;

/// The receipt of the jobs settled since `since_secs`. With the id of the
/// session key, it counts the requests of this run alone. Without one, it
/// counts every request of the workspace. The reply is the exchange's own
/// record, so a request that is still settling is not counted yet. A person
/// with no key, or with no network, gets `None`, and so does a run with more
/// pages than the time allows: a part of a total reads as a wrong total.
pub async fn receipt_since(
    settings: &Settings,
    since_secs: u64,
    session_key_id: Option<&str>,
) -> Option<Receipt> {
    let key = settings.api_key.as_deref()?;
    let exchange = Exchange::new(&settings.base_url).ok()?;
    let since_ns = since_secs.saturating_mul(1_000_000_000);
    let read = async {
        let mut jobs = vec![];
        let mut cursor: Option<String> = None;
        loop {
            let page = exchange
                .receipts(
                    key,
                    since_ns,
                    RECEIPT_PAGE,
                    cursor.as_deref(),
                    session_key_id,
                )
                .await
                .ok()?;
            jobs.extend(page.receipts);
            cursor = page.next_cursor;
            if cursor.is_none() {
                return Some(jobs);
            }
        }
    };
    let jobs = tokio::time::timeout(Duration::from_secs(4), read)
        .await
        .ok()??;
    Some(Receipt::from_jobs(&jobs))
}

/// Saves the session as the one to resume. A failure to save is not worth
/// stopping a person who just finished work.
pub fn remember(settings: &Settings, session: LastSession) {
    let Ok(mut config) = Config::load(&settings.path) else {
        return;
    };
    config.last_session = Some(session);
    let _ = config.save(&settings.path);
}

/// The tool of the last session and the words that describe it, when the
/// tool is still installed and the session can be resumed.
pub fn resume_candidate(settings: &Settings) -> Option<(&'static Tool, String)> {
    let last = settings.config.last_session.as_ref()?;
    let tool = crate::launch::find_tool(&last.tool).ok()?;
    if !installed(tool) {
        return None;
    }
    let mut hint = format!("{} · {}", last.model, ago(last.at, now_secs()));
    if let (Some(n), Some(charged)) = (last.requests, last.charged_usd) {
        hint.push_str(&format!(" · {n} requests, {}", usd(charged)));
    }
    Some((tool, hint))
}

/// The time since `at`, in words a person says: `just now`, `3h ago`.
pub fn ago(at: u64, now: u64) -> String {
    let seconds = now.saturating_sub(at);
    match seconds {
        0..=59 => "just now".to_string(),
        60..=3599 => format!("{}m ago", seconds / 60),
        3600..=86399 => format!("{}h ago", seconds / 3600),
        _ => format!("{}d ago", seconds / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(outcome: &str, charge: f64, model: &str) -> JobSummary {
        serde_json::from_value(serde_json::json!({
            "job_id": "j",
            "created_at": "2026-01-01T00:00:00Z",
            "outcome": outcome,
            "buyer_charge_usd": charge,
            "requested_model": model,
        }))
        .unwrap()
    }

    #[test]
    fn a_receipt_reads_in_one_line_and_one_more() {
        console::set_colors_enabled(false);
        let receipt = Receipt::from_jobs(&[job("settled", 0.0031, "gpt-oss-120b")]);
        assert_eq!(
            receipt.lines(Some(0.5)),
            vec![
                "1 request, $0.0031 charged, largest $0.0031 of the $0.50 cap",
                "served by gpt-oss-120b ×1",
            ]
        );
    }

    #[test]
    fn time_since_reads_as_a_person_says_it() {
        assert_eq!(ago(100, 130), "just now");
        assert_eq!(ago(0, 7200), "2h ago");
        assert_eq!(ago(0, 86400 * 3), "3d ago");
    }
}
