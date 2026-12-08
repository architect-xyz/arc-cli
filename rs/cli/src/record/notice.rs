//! The consent notice, and the question that asks for it.

use anyhow::{Result, bail};
use console::style;
use std::io::{BufRead, Write};

/// The version of the notice. A new version asks again.
pub const VERSION: u32 = 2;

fn cmd(command: &str) -> String {
    style(format!("`{command}`"))
        .color256(crate::ui::BLUE)
        .to_string()
}

fn section(title: &str) -> String {
    style(title).bold().to_string()
}

fn item(mark: console::StyledObject<&str>, text: &str) -> String {
    format!("  {} {text}", mark)
}

pub fn text(project: &str) -> String {
    let yes = || style("✔").green().bold();
    let no = || style("✘").red().bold();
    let dot = || style("•").dim();
    let rule = style("─".repeat(60)).dim();
    let lines = [
        format!(
            "{} {}{}",
            style("●").magenta(),
            style("Record the prompts of the project ").bold(),
            style(format!("{project}?"))
                .bold()
                .color256(crate::ui::BLUE)
        ),
        rule.to_string(),
        String::new(),
        section("What arc collects"),
        item(
            yes(),
            "The prompts that you type, the model and the job id of each call.",
        ),
        item(
            yes(),
            "Counts and times for each prompt: requests, tool calls, seconds, the tool name.",
        ),
        section("What it does not collect"),
        item(
            no(),
            "Answers, tool output, file contents, file names, system prompts and keys.",
        ),
        String::new(),
        section("Where the prompts go"),
        item(
            dot(),
            "They stay on this computer until you review them and publish them.",
        ),
        item(
            dot(),
            "A published prompt is private by default. You, and the operators of the",
        ),
        "    exchange when they review the project, can read it.".to_string(),
        item(
            dot(),
            "A prompt is public only if you mark that prompt public. The page then says",
        ),
        "    that your CLI recorded it.".to_string(),
        String::new(),
        section("How long it keeps them"),
        item(dot(), "Until you delete them or delete the project."),
        section("How to stop and delete"),
        item(
            dot(),
            &format!(
                "{} stops the recording. {} also",
                cmd("arc record off"),
                cmd("arc record forget")
            ),
        ),
        "    deletes the prompts on this computer.".to_string(),
        String::new(),
        format!(
            "{} {}",
            style("⚠ Warning:").yellow().bold(),
            style("a prompt can hold a secret.").yellow()
        ),
        format!(
            "  {} flags the ones that look like a secret.",
            cmd("arc record review")
        ),
        "  Read each prompt before you keep it.".to_string(),
    ];
    lines.join("\n")
}

/// Shows the notice and asks for a typed `yes`. Any other answer is a no.
/// The caller makes sure that a person is at a terminal.
pub fn ask(project: &str, input: &mut impl BufRead, out: &mut impl Write) -> Result<bool> {
    writeln!(out, "{}\n", text(project))?;
    write!(
        out,
        "{} {} ",
        style("Type").dim(),
        style("yes to allow the recording:").bold()
    )?;
    out.flush()?;
    let mut answer = String::new();
    if input.read_line(&mut answer)? == 0 {
        bail!("no answer: the notice needs a person to read it");
    }
    Ok(answer.trim().eq_ignore_ascii_case("yes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(text: &str) -> Result<bool> {
        ask("corelight", &mut text.as_bytes(), &mut Vec::new())
    }

    #[test]
    fn only_a_typed_yes_is_consent() {
        assert!(answer("yes\n").unwrap());
        assert!(answer(" YES \n").unwrap());
        for no in ["y\n", "no\n", "\n", "sure\n"] {
            assert!(!answer(no).unwrap(), "{no:?}");
        }
        assert!(answer("").is_err(), "no input is not an answer");
    }
}
