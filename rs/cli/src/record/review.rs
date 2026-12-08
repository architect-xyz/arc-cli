//! The review of recorded prompts.
//!
//! The builder decides about each pending prompt: keep it, drop it, redact it
//! or mark it public. A prompt that the scan flagged needs a typed `yes`
//! before it is kept. The queue is saved after each decision, so a quit loses
//! nothing.

use super::store::{Entry, Status, Store};
use anyhow::Result;
use std::io::{BufRead, Write};

/// What one review changed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub kept: usize,
    pub dropped: usize,
    /// Pending prompts that the builder did not decide.
    pub left: usize,
}

/// The shortest text that a list shows for one prompt.
const LIST_CHARS: usize = 70;

fn one_line(text: &str, limit: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &flat[..end]),
        None => flat,
    }
}

fn status_word(entry: &Entry) -> &'static str {
    match (entry.status, entry.public) {
        (Status::Pending, _) => "pending",
        (Status::Kept, true) => "kept, public",
        (Status::Kept, false) => "kept",
        (Status::Dropped, _) => "dropped",
    }
}

/// Prints the queue, one line for each prompt, and decides nothing.
pub fn list(store: &Store, out: &mut impl Write) -> Result<()> {
    let entries = store.entries();
    if entries.is_empty() {
        writeln!(out, "no prompts are recorded")?;
    }
    for entry in &entries {
        let flag = if entry.is_held() {
            " (may hold a secret)"
        } else {
            ""
        };
        writeln!(
            out,
            "{}  {:<12} {}{flag}",
            entry.id,
            status_word(entry),
            one_line(&entry.text, LIST_CHARS)
        )?;
    }
    Ok(())
}

enum Step {
    /// The builder decided, or skipped. Go to the next prompt.
    Next,
    Quit,
}

/// Asks about each pending prompt, in the order that they were recorded.
pub fn run(store: &Store, input: &mut impl BufRead, out: &mut impl Write) -> Result<Outcome> {
    let mut entries = store.entries();
    let pending: Vec<usize> = (0..entries.len())
        .filter(|&i| entries[i].status == Status::Pending)
        .collect();
    let mut outcome = Outcome::default();
    if pending.is_empty() {
        writeln!(out, "no prompt waits for a decision")?;
        return Ok(outcome);
    }
    for (position, &index) in pending.iter().enumerate() {
        let step = decide(
            store,
            &mut entries,
            index,
            (position + 1, pending.len()),
            &mut outcome,
            input,
            out,
        )?;
        store.save(&entries)?;
        if matches!(step, Step::Quit) {
            break;
        }
    }
    outcome.left = entries
        .iter()
        .filter(|entry| entry.status == Status::Pending)
        .count();
    Ok(outcome)
}

fn decide(
    store: &Store,
    entries: &mut [Entry],
    index: usize,
    (number, total): (usize, usize),
    outcome: &mut Outcome,
    input: &mut impl BufRead,
    out: &mut impl Write,
) -> Result<Step> {
    loop {
        show(&entries[index], number, total, out)?;
        write!(
            out,
            "keep [k], public [p], drop [d], redact [r], skip [s], quit [q]: "
        )?;
        out.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(Step::Quit);
        }
        match line.trim().to_lowercase().as_str() {
            key @ ("k" | "p") => {
                if entries[index].is_held() && !confirm_secret(input, out)? {
                    writeln!(out, "not kept")?;
                    continue;
                }
                entries[index].status = Status::Kept;
                entries[index].public = key == "p";
                outcome.kept += 1;
                return Ok(Step::Next);
            }
            "d" => {
                entries[index].status = Status::Dropped;
                outcome.dropped += 1;
                return Ok(Step::Next);
            }
            "r" => {
                entries[index].redact();
                store.save(entries)?;
            }
            "s" => return Ok(Step::Next),
            "q" => return Ok(Step::Quit),
            other => writeln!(out, "`{other}` is not a choice")?,
        }
    }
}

fn show(entry: &Entry, number: usize, total: usize, out: &mut impl Write) -> Result<()> {
    writeln!(
        out,
        "\n[{number}/{total}] model {}  job {}",
        entry.model.as_deref().unwrap_or("unknown"),
        entry.job_id
    )?;
    for line in entry.text.lines() {
        writeln!(out, "  {line}")?;
    }
    if entry.truncated {
        writeln!(out, "  … the recorder cut the text here")?;
    }
    if entry.is_held() {
        writeln!(out, "  ! may hold: {}", entry.flags.join(", "))?;
    }
    Ok(())
}

fn confirm_secret(input: &mut impl BufRead, out: &mut impl Write) -> Result<bool> {
    write!(
        out,
        "This prompt may hold a secret. Type yes to keep it as it is: "
    )?;
    out.flush()?;
    let mut answer = String::new();
    input.read_line(&mut answer)?;
    Ok(answer.trim().eq_ignore_ascii_case("yes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_with(texts: &[&str]) -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path().join("q"));
        for (i, text) in texts.iter().enumerate() {
            let entry = Entry::new(
                (*text).to_string(),
                false,
                Some("m".into()),
                format!("job-{i}"),
                1,
            );
            store.add(&entry).unwrap();
        }
        (dir, store)
    }

    fn review(store: &Store, answers: &str) -> (Outcome, String) {
        let mut out = Vec::new();
        let outcome = run(store, &mut answers.as_bytes(), &mut out).unwrap();
        (outcome, String::from_utf8(out).unwrap())
    }

    fn statuses(store: &Store) -> Vec<(Status, bool)> {
        store
            .entries()
            .iter()
            .map(|e| (e.status, e.public))
            .collect()
    }

    #[test]
    fn each_choice_changes_the_prompt_and_is_saved() {
        let (_dir, store) = store_with(&["one", "two", "three", "four"]);
        let (outcome, _) = review(&store, "k\np\nd\ns\n");
        assert_eq!(
            outcome,
            Outcome {
                kept: 2,
                dropped: 1,
                left: 1
            }
        );
        assert_eq!(
            statuses(&store),
            [
                (Status::Kept, false),
                (Status::Kept, true),
                (Status::Dropped, false),
                (Status::Pending, false),
            ]
        );
    }

    #[test]
    fn a_quit_keeps_the_decisions_made_so_far() {
        let (_dir, store) = store_with(&["one", "two", "three"]);
        let (outcome, _) = review(&store, "k\nq\n");
        assert_eq!(
            outcome,
            Outcome {
                kept: 1,
                dropped: 0,
                left: 2
            }
        );
        assert_eq!(store.tally().kept, 1);
        let (outcome, _) = review(&store, "");
        assert_eq!(outcome.left, 2, "an end of input is a quit");
    }

    #[test]
    fn a_flagged_prompt_needs_a_typed_yes() {
        let (_dir, store) = store_with(&["use sk-liquid-abcdef0123456789abcd"]);
        let (outcome, out) = review(&store, "k\nno\nq\n");
        assert_eq!(outcome.kept, 0);
        assert!(out.contains("may hold: an API key"));
        assert!(out.contains("not kept"));
        assert_eq!(statuses(&store), [(Status::Pending, false)]);
        let (outcome, _) = review(&store, "k\nyes\n");
        assert_eq!(outcome.kept, 1);
    }

    #[test]
    fn redact_removes_the_secret_and_clears_the_hold() {
        let (_dir, store) = store_with(&["use sk-liquid-abcdef0123456789abcd now"]);
        let (outcome, out) = review(&store, "r\nk\n");
        assert_eq!(outcome.kept, 1, "no typed yes after a redact");
        assert!(out.contains("[redacted]"));
        let entry = &store.entries()[0];
        assert!(entry.text.contains("[redacted]") && !entry.is_held());
    }

    #[test]
    fn a_choice_that_does_not_exist_asks_again() {
        let (_dir, store) = store_with(&["one"]);
        let (outcome, out) = review(&store, "x\nd\n");
        assert!(out.contains("`x` is not a choice"));
        assert_eq!(outcome.dropped, 1);
    }

    #[test]
    fn the_list_shows_the_state_and_decides_nothing() {
        let (_dir, store) = store_with(&["first prompt", "token=abcdefgh1234"]);
        let mut out = Vec::new();
        list(&store, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("pending"));
        assert!(text.contains("first prompt"));
        assert!(text.contains("(may hold a secret)"));
        assert_eq!(store.tally().pending, 2);
        let (_empty_dir, empty) = store_with(&[]);
        let mut out = Vec::new();
        list(&empty, &mut out).unwrap();
        assert!(String::from_utf8(out).unwrap().contains("no prompts"));
    }
}
