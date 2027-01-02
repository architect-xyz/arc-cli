//! Text for the terminal.

use crate::money::Usd;
use anyhow::{Result, bail};
use serde_json::Value;
use std::io::IsTerminal;

/// Text of another person with no control character, so that a message cannot
/// send a command to the terminal. A line break stays.
pub fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| *c == '\n' || !(c.is_control() || is_direction_mark(*c)))
        .collect()
}

/// A mark that changes the order in which a terminal shows the text after it.
fn is_direction_mark(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// The text of a field, or `-`.
pub fn text(value: &Value) -> String {
    match value {
        Value::Null => "-".into(),
        Value::String(text) => clean(text).replace('\n', " "),
        other => other.to_string(),
    }
}

/// The day of an RFC 3339 time.
pub fn day(value: &Value) -> String {
    text(value).chars().take(10).collect()
}

/// A state such as `NEEDS_ANSWER`, in plain words.
pub fn state(value: &Value) -> String {
    text(value).to_lowercase().replace('_', " ")
}

pub fn nanos(value: &Value) -> String {
    value
        .as_i64()
        .map_or_else(|| "-".into(), |nanos| Usd(nanos).to_string())
}

pub fn usd(value: &Value) -> String {
    Usd::from_json(value).map_or_else(|| "-".into(), |usd| usd.to_string())
}

/// Basis points as a percentage: 9990 is `99.9%`.
pub fn percent(value: &Value) -> String {
    let Some(bps) = value.as_u64() else {
        return "-".into();
    };
    let part = format!("{:02}", bps % 100);
    match part.trim_end_matches('0') {
        "" => format!("{}%", bps / 100),
        part => format!("{}.{part}%", bps / 100),
    }
}

pub fn table(header: &[&str], rows: &[Vec<String>]) -> String {
    let width = |col: usize| {
        rows.iter()
            .map(|row| row[col].chars().count())
            .chain([header[col].len()])
            .max()
            .unwrap_or(0)
    };
    let widths: Vec<usize> = (0..header.len()).map(width).collect();
    let line = |cells: Vec<String>| {
        cells
            .iter()
            .zip(&widths)
            .map(|(cell, width)| format!("{cell:<width$}"))
            .collect::<Vec<_>>()
            .join("  ")
            .trim_end()
            .to_string()
    };
    let mut lines = vec![line(header.iter().map(|h| h.to_uppercase()).collect())];
    lines.extend(rows.iter().cloned().map(line));
    lines.join("\n")
}

pub fn json(value: &Value) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

/// Asks before a change that a buyer sees. `yes` is the `--yes` flag.
pub fn confirm(question: &str, yes: bool) -> Result<()> {
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        bail!("{question}\nAdd --yes to confirm without a terminal.");
    }
    if !dialoguer::Confirm::new()
        .with_prompt(question)
        .default(false)
        .interact()?
    {
        bail!("nothing was sent");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_message_cannot_send_a_command_to_the_terminal() {
        assert_eq!(clean("a\u{1b}[2Jb\r\nc\u{7}\u{202e}d"), "a[2Jb\ncd");
    }

    #[test]
    fn basis_points_print_as_a_percentage() {
        for (bps, shown) in [(9990, "99.9%"), (10_000, "100%"), (9905, "99.05%")] {
            assert_eq!(percent(&json!(bps)), shown);
        }
    }
}
