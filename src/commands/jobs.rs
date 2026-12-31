//! `arc job`: list settled jobs and read one.

use crate::api::{Exchange, JobDetail, JobSummary};
use crate::config::Settings;
use crate::ui::{interactive, table, usd};
use anyhow::{Context, Result};
use console::style;
use dialoguer::{FuzzySelect, theme::ColorfulTheme};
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
            .receipts(key, since_ns, request.limit, None, None)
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

    let mut jobs: Vec<JobSummary> = vec![];
    let mut cursor: Option<String> = None;
    let mut more = true;
    let mut selected = 0;
    loop {
        if more && (jobs.is_empty() || selected == jobs.len()) {
            let page = exchange
                .receipts(key, since_ns, request.limit, cursor.as_deref(), None)
                .await
                .map_err(explain_key)?;
            cursor = page.next_cursor;
            more = cursor.is_some();
            jobs.extend(page.receipts);
        }
        if jobs.is_empty() {
            println!("no jobs in the last {} days", request.days);
            return Ok(());
        }
        let mut lines: Vec<String> = jobs.iter().map(job_line).collect();
        if more {
            lines.push(style("load more…").dim().to_string());
        }
        let Some(choice) = FuzzySelect::with_theme(&ColorfulTheme::default())
            .with_prompt("Job (type to filter, Esc to quit)")
            .items(&lines)
            .default(selected.min(lines.len() - 1))
            .interact_opt()?
        else {
            return Ok(());
        };
        selected = choice;
        if let Some(job) = jobs.get(choice) {
            show_job(&exchange, key, &job.job_id, false).await?;
        }
    }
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
    ]);
    if let Some(fee) = job.charge.fee_usd {
        rows.push(("fee", usd(fee)));
    }
    rows.extend([
        ("credits", usd(job.charge.credits_usd)),
        ("charged", usd(job.charge.total_usd)),
    ]);
    if let Some(failure) = &job.failure {
        rows.push(("failure", format!("{}: {}", failure.code, failure.message)));
    }
    let mut out: Vec<String> = rows
        .into_iter()
        .map(|(label, value)| format!("{}  {value}", style(format!("{label:<11}")).dim()))
        .collect();
    out.insert(0, String::new());
    out.push(String::new());
    out.join("\n")
}

/// A refusal of the saved key, in words for the person.
fn explain_key(e: anyhow::Error) -> anyhow::Error {
    match e
        .downcast_ref::<crate::api::ApiError>()
        .map(|e| e.status.as_u16())
    {
        Some(401) => e.context("the exchange did not accept the saved API key: run `arc login` for a new one"),
        Some(403) => e.context("the saved API key cannot read the account: make one with `arc keys create --scope read`"),
        _ => e,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page(charge: serde_json::Value) -> String {
        let job: JobDetail = serde_json::from_value(json!({
            "job_id": "job_1",
            "status": "settled",
            "created_at": "2026-12-29T00:00:00Z",
            "charge": charge,
            "usage": { "tokens_in": 10, "tokens_cached": 0, "tokens_out": 5 },
            "timing": { "service": "standard" },
        }))
        .expect("a job that arc can read");
        console::strip_ansi_codes(&job_detail(&job)).into_owned()
    }

    #[test]
    fn a_job_shows_its_fee_only_when_the_exchange_sends_one() {
        let mut charge = json!({
            "cap_usd": 0.02,
            "estimated_usd": 0.01,
            "fee_usd": 0.0005,
            "credits_usd": 0.0,
            "total_usd": 0.0105,
        });
        assert!(page(charge.clone()).contains("\nfee "));

        charge.as_object_mut().expect("an object").remove("fee_usd");
        let shown = page(charge);
        assert!(!shown.contains("\nfee "), "{shown}");
        assert!(shown.contains("\ncharged "), "{shown}");
    }
}
