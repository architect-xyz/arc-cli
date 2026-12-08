//! Plain-text formatting and the spinner shared by the commands.

use console::{Term, measure_text_width, style};
use std::fmt::Display;
use std::io::IsTerminal;
use std::time::Duration;
use tokio::task::JoinHandle;

/// The Architect navy (`logo-navy`, #2C4170) and blue (`bid`, #3F6FB0), as the xterm 256-colour
/// numbers that come nearest. A terminal with 24-bit colour shows the exact values.
pub const NAVY: u8 = 60;
pub const BLUE: u8 = 67;

/// The brand colour that a 256-colour number stands for, when it has one.
pub fn brand_rgb(number: u8) -> Option<(u8, u8, u8)> {
    match number {
        NAVY => Some((0x2C, 0x41, 0x70)),
        BLUE => Some((0x3F, 0x6F, 0xB0)),
        _ => None,
    }
}

/// Whether the terminal says that it shows 24-bit colour.
pub fn truecolor() -> bool {
    static TRUECOLOR: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TRUECOLOR.get_or_init(|| {
        std::env::var("COLORTERM").is_ok_and(|v| v.contains("truecolor") || v.contains("24bit"))
    })
}

/// Text in an xterm 256-colour number, in the exact brand colour where the
/// terminal can show it.
pub fn paint(text: impl Display, number: u8, bold: bool) -> String {
    if let (true, Some((r, g, b))) = (truecolor() && console::colors_enabled(), brand_rgb(number)) {
        let weight = if bold { "1;" } else { "" };
        return format!("\x1b[{weight}38;2;{r};{g};{b}m{text}\x1b[0m");
    }
    let styled = style(text).color256(number);
    if bold { styled.bold() } else { styled }.to_string()
}

/// Whether a person is at the keyboard and the screen. Prompts need both.
pub fn interactive() -> bool {
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

/// Asks a yes or no question at a terminal. The default is no.
pub fn confirm(prompt: impl Into<String>) -> anyhow::Result<bool> {
    Ok(dialoguer::Confirm::new()
        .with_prompt(prompt)
        .default(false)
        .interact()?)
}

/// Dollars. A small amount keeps more digits, so a $0.0004 request is not $0.00.
pub fn usd(amount: f64) -> String {
    let abs = amount.abs();
    if abs == 0.0 || abs >= 0.01 {
        format!("${amount:.2}")
    } else {
        format!("${amount:.4}")
    }
}

/// Lays out rows in columns, with a dim header. A cell may carry colour.
pub fn table(header: &[&str], rows: &[Vec<String>]) -> String {
    let widths: Vec<usize> = (0..header.len())
        .map(|col| {
            rows.iter()
                .map(|row| measure_text_width(&row[col]))
                .chain([header[col].len()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cells: Vec<String>| {
        let padded: Vec<String> = cells
            .iter()
            .zip(&widths)
            .map(|(cell, width)| {
                format!(
                    "{cell}{}",
                    " ".repeat(width.saturating_sub(measure_text_width(cell)))
                )
            })
            .collect();
        padded.join("  ").trim_end().to_string()
    };
    let mut out = vec![
        style(line(header.iter().map(|h| h.to_uppercase()).collect()))
            .dim()
            .to_string(),
    ];
    out.extend(rows.iter().map(|row| line(row.clone())));
    out.join("\n")
}

/// Shows a step in progress on stderr. When stderr is not a terminal, the
/// spinner shows nothing and only `finish` prints.
pub struct Spinner(Option<JoinHandle<()>>);

impl Spinner {
    pub fn start(message: impl Into<String>) -> Self {
        let message = message.into();
        Self(std::io::stderr().is_terminal().then(|| {
            tokio::spawn(async move {
                let term = Term::stderr();
                let _ = term.hide_cursor();
                for frame in ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]
                    .iter()
                    .cycle()
                {
                    let _ = term.clear_line();
                    let _ = term.write_str(&format!("  {} {message}", style(frame).color256(BLUE)));
                    tokio::time::sleep(Duration::from_millis(80)).await;
                }
            })
        }))
    }

    /// Replaces the spinner with a check mark and `message`.
    pub fn finish(self, message: impl Display) {
        drop(self);
        eprintln!("  {} {message}", style("✓").green());
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        if let Some(task) = self.0.take() {
            task.abort();
            let term = Term::stderr();
            let _ = term.clear_line();
            let _ = term.show_cursor();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_amounts_keep_their_digits() {
        assert_eq!(usd(0.0), "$0.00");
        assert_eq!(usd(12.345), "$12.35");
        assert_eq!(usd(0.0004), "$0.0004");
        assert_eq!(usd(-1.5), "$-1.50");
    }
}
