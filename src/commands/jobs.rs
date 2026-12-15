//! `arc job`: list settled jobs and read one.

use super::explain_key;
use crate::api::{Exchange, JobDetail, JobSummary};
use crate::config::Settings;
use crate::ui::{browse, details, interactive, table, usd};
use anyhow::{Context, Result};
use std::time::Duration;

/// The UTC days that `arc job` lists when no `--days` is given.
pub const DEFAULT_DAYS: u32 = 7;

/// What `arc job` was asked for.
pub struct Jobs {
    pub job_id: Option<String>,
    pub days: u32,
    pub limit: u32,
    pub json: bool,
}

/// Lists the receipts of the account and shows one. In a terminal the person
/// picks a job from the list, reads it, and returns to the list. Otherwise the
/// command prints the first page, or the job named by `job_id`.
///
/// The records come from the exchange with the saved API key, the same
/// key that the coding agents use. A spend key can read them.
pub async fn jobs(settings: &Settings, request: Jobs) -> Result<()> {
    let key = settings.require_key()?;
    let exchange = Exchange::new(&settings.base_url)?;
    if let Some(job_id) = &request.job_id {
        return show_job(&exchange, key, job_id, request.json).await;
    }
    let since_ns = since_ns(request.days)?;
    if request.json || !interactive() {
        let page = exchange
            .receipts(key, since_ns, request.limit, None)
            .await
            .map_err(explain_key)?;
        if request.json {
            println!("{}", serde_json::to_string_pretty(&page.receipts)?);
        } else if page.receipts.is_empty() {
            println!("no jobs in the last {} days", request.days);
        } else {
            println!("{}", jobs_table(&page.receipts));
        }
        return Ok(());
    }

    browse(
        "Job",
        &format!("no jobs in the last {} days", request.days),
        async |cursor| {
            let page = exchange
                .receipts(key, since_ns, request.limit, cursor.as_deref())
                .await
                .map_err(explain_key)?;
            Ok((page.receipts, page.next_cursor))
        },
        job_line,
        async |job: &JobSummary| show_job(&exchange, key, &job.job_id, false).await,
    )
    .await
}

/// The start of the window as unix nanoseconds.
fn since_ns(days: u32) -> Result<u64> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .context("the clock is before 1970")?;
    let back = Duration::from_secs(u64::from(days) * 86_400);
    Ok(now.saturating_sub(back).as_nanos() as u64)
}

fn day_and_time(at: &str) -> String {
    at.get(..19).unwrap_or(at).replace('T', " ")
}

fn job_line(job: &JobSummary) -> String {
    format!(
        "{}  {}  {:<10} {:>9}  {}  {}",
        day_and_time(job.settled_at.as_deref().unwrap_or(&job.created_at)),
        job.job_id,
        job.outcome.to_lowercase(),
        usd(job.buyer_charge_usd),
        job.model(),
        job.provider_slug.as_deref().unwrap_or("-"),
    )
}

fn jobs_table(jobs: &[JobSummary]) -> String {
    let rows: Vec<Vec<String>> = jobs
        .iter()
        .map(|j| {
            vec![
                j.job_id.clone(),
                day_and_time(j.settled_at.as_deref().unwrap_or(&j.created_at)),
                j.outcome.to_lowercase(),
                j.model().to_string(),
                j.provider_slug.clone().unwrap_or_else(|| "-".into()),
                j.meters.tokens_in().to_string(),
                j.meters.generation.to_string(),
                usd(j.buyer_charge_usd),
            ]
        })
        .collect();
    table(
        &[
            "job", "settled", "outcome", "model", "provider", "in", "out", "charged",
        ],
        &rows,
    )
}

async fn show_job(exchange: &Exchange, key: &str, job_id: &str, json: bool) -> Result<()> {
    let reply = exchange.job(key, job_id).await.map_err(explain_key)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&reply)?);
        return Ok(());
    }
    let block = reply
        .get("exchange")
        .cloned()
        .context("the exchange sent a job this CLI cannot read")?;
    let job: JobDetail =
        serde_json::from_value(block).context("the exchange sent a job this CLI cannot read")?;
    println!("{}", job_detail(&job));
    Ok(())
}

fn job_detail(job: &JobDetail) -> String {
    let ms = |v: Option<u64>| v.map_or("-".to_string(), |v| format!("{v} ms"));
    let (requested, served) = job
        .addressing
        .as_ref()
        .map_or(("-", "-"), |a| (&a.requested, &a.served_model));
    let mut rows: Vec<(&str, String)> = vec![
        ("job", job.job_id.clone()),
        ("status", job.status.clone()),
        ("requested", requested.to_string()),
        ("served", served.to_string()),
        (
            "provider",
            job.provider_slug.clone().unwrap_or_else(|| "-".into()),
        ),
        ("created", job.created_at.clone()),
        (
            "settled",
            job.settled_at.clone().unwrap_or_else(|| "-".into()),
        ),
        (
            "finish",
            job.finish_reason.clone().unwrap_or_else(|| "-".into()),
        ),
        ("service", job.timing.service.replace('_', " ")),
        ("first token", ms(job.timing.ttft_ms)),
        ("completion", ms(job.timing.completion_ms)),
        (
            "tokens in",
            format!(
                "{} ({} cached)",
                job.usage.tokens_in, job.usage.tokens_cached
            ),
        ),
        ("tokens out", job.usage.tokens_out.to_string()),
    ];
    if let Some(reasoning) = job.usage.reasoning_tokens {
        rows.push(("reasoning", reasoning.to_string()));
    }
    rows.extend([
        ("cap", usd(job.charge.cap_usd)),
        ("estimate", usd(job.charge.estimated_usd)),
        ("fee", usd(job.charge.fee_usd)),
        ("credits", usd(job.charge.credits_usd)),
        ("charged", usd(job.charge.total_usd)),
    ]);
    if let Some(failure) = &job.failure {
        rows.push(("failure", format!("{}: {}", failure.code, failure.message)));
    }
    details(rows)
}
