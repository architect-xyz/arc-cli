//! `arc record`: records the prompts of a project on this computer.

use crate::api::{PromptUpload, Scope};
use crate::config::Settings;
use crate::record::store::{Store, Tally};
use crate::record::{link, notice, review, settings as shared};
use crate::session::now_secs;
use anyhow::{Context, Result, bail};
use console::style;
use serde_json::json;
use std::io::{IsTerminal, stdin, stdout};

/// The address of the project: the one typed, else the one of this folder.
fn slug_of(settings: &Settings, typed: Option<&str>) -> Result<String> {
    match link::resolve(settings, typed)? {
        Some(link) => Ok(link.slug),
        None => bail!("no project: give the address, or run `arc project link <slug>` here"),
    }
}

fn store_of(settings: &Settings, typed: Option<&str>) -> Result<(String, Store)> {
    let slug = slug_of(settings, typed)?;
    let store = Store::of(&settings.path, &slug);
    Ok((slug, store))
}

/// A person must read the notice and the prompts. A script, a pipe or a coding
/// agent does not have a terminal, so it cannot do either.
fn require_person(what: &str) -> Result<()> {
    if stdin().is_terminal() && stdout().is_terminal() {
        return Ok(());
    }
    bail!("{what} needs a person at a terminal: a script or a coding agent cannot do it")
}

/// `arc record <slug> --prompts`: shows the notice and records the consent.
pub fn enable(settings: &Settings, typed: Option<&str>) -> Result<()> {
    let (slug, store) = store_of(settings, typed)?;
    if store.consent().is_some() {
        println!("recording the prompts of {slug} is already on");
        return Ok(());
    }
    require_person("the consent")?;
    let allowed = notice::ask(&slug, &mut stdin().lock(), &mut stdout())?;
    if !allowed {
        println!("nothing is recorded");
        return Ok(());
    }
    store.give_consent(&slug, now_secs())?;
    println!(
        "{} recording the prompts of {} is on",
        style("✓").green().bold(),
        style(&slug).bold()
    );
    println!(
        "  A run of a tool for this project, in a linked folder or with `--project {slug}`, queues your prompts here."
    );
    println!("  Read them with `arc record review`. Nothing leaves this computer.");
    Ok(())
}

fn counts(tally: &Tally) -> String {
    format!(
        "{} pending, {} kept, {} dropped, {} held for a possible secret",
        tally.pending, tally.kept, tally.dropped, tally.held
    )
}

pub fn status(settings: &Settings, typed: Option<&str>, as_json: bool) -> Result<()> {
    let linked = link::resolve(settings, typed)?;
    let Some(linked) = linked else {
        if as_json {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({ "project": null }))?
            );
        } else {
            println!("this folder has no project link. Run `arc project link <slug>`.");
        }
        return Ok(());
    };
    let store = Store::of(&settings.path, &linked.slug);
    let consent = store.consent();
    let tally = store.tally();
    if as_json {
        let value = json!({
            "project": linked.slug,
            "tag": linked.tag,
            "recording": consent.is_some(),
            "consent_at": consent.as_ref().map(|c| c.at),
            "pending": tally.pending,
            "kept": tally.kept,
            "dropped": tally.dropped,
            "held": tally.held,
            "queue": store.dir(),
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    println!(
        "project   {} (cost tag {})",
        style(&linked.slug).bold(),
        linked.tag
    );
    if let Some(app) = settings.app_url.as_deref() {
        println!("page      {app}/projects/{}", linked.slug);
    }
    println!(
        "prompts   {}",
        if consent.is_some() {
            "recording is on"
        } else {
            "recording is off. `arc record --prompts` turns it on."
        }
    );
    println!("queue     {}", counts(&tally));
    let waiting = store.waiting_upload().len();
    if waiting > 0 {
        println!("          {waiting} kept, not uploaded. `arc record publish` sends them.");
    }
    Ok(())
}

pub fn review(settings: &Settings, typed: Option<&str>, list_only: bool) -> Result<()> {
    let (slug, store) = store_of(settings, typed)?;
    if list_only {
        return review::list(&store, &mut stdout());
    }
    require_person("the review")?;
    println!("Reviewing the prompts of {slug}. Nothing leaves this computer.");
    let outcome = review::run(&store, &mut stdin().lock(), &mut stdout())?;
    println!(
        "\nkept {}, dropped {}, {} still pending",
        outcome.kept, outcome.dropped, outcome.left
    );
    if outcome.kept > 0 {
        println!(
            "Run `arc record publish` to upload the kept prompts. Nothing has left this computer yet."
        );
    }
    Ok(())
}

/// The most prompts that one upload holds. The exchange refuses more.
const BATCH: usize = 50;

/// The first line of a prompt, cut for a list.
fn first_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    let mut cut: String = line.chars().take(90).collect();
    if cut.chars().count() < line.chars().count() || text.lines().nth(1).is_some() {
        cut.push('…');
    }
    cut
}

/// The settings of this folder that a page may carry, or an empty string.
fn settings_to_share() -> Result<(String, Option<std::path::PathBuf>)> {
    let dir = std::env::current_dir().context("cannot read the current folder")?;
    let Some(path) = crate::config::project::find(&dir) else {
        return Ok((String::new(), None));
    };
    let file = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    Ok((shared::shareable(&file)?, Some(path)))
}

/// `arc record publish`: shows what leaves this computer, and sends it to
/// the project after a person types yes. That is the settings of this folder,
/// which a page may carry, and the prompts that you kept in
/// `arc record review`.
///
/// A prompt goes only if recording consent is on here, and the exchange checks
/// the consent again. Private is the default for each prompt. A script or a
/// coding agent cannot answer the question.
pub async fn publish(settings: &Settings, typed: Option<&str>, clear: bool) -> Result<()> {
    let (slug, store) = store_of(settings, typed)?;
    require_person("publishing")?;
    let waiting = if clear {
        vec![]
    } else {
        store.waiting_upload()
    };
    let (text, path) = if clear {
        (String::new(), None)
    } else {
        settings_to_share()?
    };
    if !clear && text.is_empty() && waiting.is_empty() {
        match path {
            Some(path) => println!("{} has no settings that a page can carry.", path.display()),
            None => println!(
                "this folder has no `.arc/config.toml`, so there are no settings to share."
            ),
        }
        println!(
            "No kept prompt waits for upload. Run `arc record review` to decide about prompts."
        );
        println!("To remove the settings that a page shows now, run `arc record publish --clear`.");
        return Ok(());
    }
    if !waiting.is_empty() && store.consent().is_none() {
        bail!(
            "recording is off for {slug}: run `arc record --prompts` to read the notice and give consent"
        );
    }

    if !text.is_empty() {
        println!(
            "{} The page of {slug} will show these settings, and anyone can copy them:\n",
            style("●").magenta()
        );
        for line in text.lines() {
            println!("  {line}");
        }
        println!(
            "\n  Removed: workspace, exchange_project, worktree.setup and worktree.copy. A page never carries them."
        );
    }
    if !waiting.is_empty() {
        let public = waiting.iter().filter(|e| e.public).count();
        println!(
            "\n{} {} prompt{} to upload, {} public:\n",
            style("●").magenta(),
            waiting.len(),
            if waiting.len() == 1 { "" } else { "s" },
            public
        );
        for entry in &waiting {
            let mark = if entry.public { "public " } else { "private" };
            println!("  {mark}  {}", first_line(&entry.text));
        }
        println!(
            "\n  The exchange keeps each prompt encrypted. A private prompt is read only by you and by the"
        );
        println!(
            "  operators who review the project. A public prompt shows on the page when it is on show."
        );
    }
    let question = if clear {
        format!("\nRemove the published settings from {slug}? Type yes: ")
    } else {
        "\nSend this to the exchange? Type yes: ".to_string()
    };
    print!("{question}");
    std::io::Write::flush(&mut stdout())?;
    let mut answer = String::new();
    stdin()
        .read_line(&mut answer)
        .context("cannot read the answer")?;
    if !answer.trim().eq_ignore_ascii_case("yes") {
        println!("nothing is sent");
        return Ok(());
    }
    if !settings.config.cli_scopes.contains(&Scope::Projects) {
        bail!("your token cannot change a project: run `arc login --projects`");
    }
    let (account, token) = super::session(settings)?;
    let failed = |e: anyhow::Error, what: &str| {
        super::explain(e).context(format!("could not {what} of {slug}"))
    };

    if clear || !text.is_empty() {
        account
            .publish_cli_settings(token, &slug, &text)
            .await
            .map_err(|e| failed(e, "update the settings"))?;
        if clear {
            println!(
                "{} removed the published settings of {slug}",
                style("✓").green().bold()
            );
        } else {
            println!(
                "{} published the settings of {}",
                style("✓").green().bold(),
                style(&slug).bold()
            );
        }
    }
    if !waiting.is_empty() {
        account
            .give_prompt_consent(token, &slug, notice::VERSION)
            .await
            .map_err(|e| failed(e, "record the consent"))?;
        let mut sent = 0;
        let mut unknown = 0;
        for chunk in waiting.chunks(BATCH) {
            let batch: Vec<PromptUpload<'_>> = chunk
                .iter()
                .map(|e| PromptUpload {
                    id: &e.id,
                    job_id: &e.job_id,
                    model: e.model.as_deref(),
                    text: &e.text,
                    public: e.public,
                    recorded_at: e.at,
                    requests: e.activity.requests,
                    tool_calls: e.activity.tool_calls,
                    active_secs: e.active_secs(),
                    session: e.activity.session.as_deref(),
                    tool: e.activity.tool.as_deref(),
                })
                .collect();
            let reply = account
                .upload_prompts(token, &slug, notice::VERSION, &batch)
                .await
                .map_err(|e| failed(e, "upload the prompts"))?;
            // A prompt that the exchange already has counts as sent.
            let mut done = reply.stored.clone();
            done.extend(
                reply
                    .skipped
                    .iter()
                    .filter(|s| s.reason == "stored")
                    .map(|s| s.id.clone()),
            );
            unknown += reply
                .skipped
                .iter()
                .filter(|s| s.reason == "unknown_job")
                .count();
            sent += reply.stored.len();
            store.mark_uploaded(&done)?;
        }
        println!(
            "{} uploaded {sent} prompt{} to {}",
            style("✓").green().bold(),
            if sent == 1 { "" } else { "s" },
            style(&slug).bold()
        );
        if unknown > 0 {
            println!(
                "  {unknown} prompt{} left out: the exchange has no job of this project with that id. They stay here.",
                if unknown == 1 { " was" } else { "s were" }
            );
        }
    }
    println!(
        "  A project under review cannot change. A change to a project on show sends it back to review."
    );
    Ok(())
}

/// Stops the recording. The prompts that were queued stay.
pub fn off(settings: &Settings, typed: Option<&str>) -> Result<()> {
    let (slug, store) = store_of(settings, typed)?;
    store.withdraw_consent()?;
    println!("recording the prompts of {slug} is off. The queued prompts stay on this computer.");
    Ok(())
}

/// Stops the recording and deletes the queued prompts of this computer.
pub fn forget(settings: &Settings, typed: Option<&str>, yes: bool) -> Result<()> {
    let (slug, store) = store_of(settings, typed)?;
    if !yes {
        require_person("the deletion")?;
        print!("Delete every prompt of {slug} on this computer? Type yes: ");
        std::io::Write::flush(&mut stdout())?;
        let mut answer = String::new();
        stdin()
            .read_line(&mut answer)
            .context("cannot read the answer")?;
        if !answer.trim().eq_ignore_ascii_case("yes") {
            println!("nothing is deleted");
            return Ok(());
        }
    }
    store.forget()?;
    println!(
        "{} deleted the recorded prompts of {slug}",
        style("✓").green().bold()
    );
    Ok(())
}
