//! The animated ARCHITECT banner at the top of the interactive menu, beside the
//! Architect mark.
//!
//! The word is set in thin half-block letters. It opens dim, and a band of
//! deep blue light sweeps across it from left to right, as the glitter sweeps across
//! the stage of the web site. Then the word rests in the colour of the terminal.

use crate::ui::interactive;
use console::{Term, colors_enabled};
use std::io::Write;
use std::time::Duration;

const ROWS: usize = 5;
const GLYPH_WIDTH: usize = 5;
pub const FRAMES: u32 = 30;
const FRAME_TIME: Duration = Duration::from_millis(40);
/// The Architect navy to its blue and a little lighter, as xterm 256-colour numbers. The light never turns pale.
const RAMP: [u8; 8] = [60, 60, 67, 67, 67, 68, 68, 68];
/// The colour of a cell that the sweep has not reached, and of the rule.
const DIM: u8 = 240;
/// Columns that the band of light covers behind its head.
const BAND: f64 = 8.0;

const LETTERS: [[&str; ROWS]; 9] = [
    ["▄▀▀▀▄", "█   █", "█▄▄▄█", "█   █", "█   █"],
    ["█▀▀▀▄", "█   █", "█▀█▀ ", "█  ▀▄", "█   █"],
    ["▄▀▀▀▄", "█    ", "█    ", "█    ", "▀▄▄▄▀"],
    ["█   █", "█   █", "█▀▀▀█", "█   █", "█   █"],
    ["▀▀█▀▀", "  █  ", "  █  ", "  █  ", "▄▄█▄▄"],
    ["▀▀█▀▀", "  █  ", "  █  ", "  █  ", "  █  "],
    ["█▀▀▀▀", "█    ", "█▀▀▀ ", "█    ", "█▄▄▄▄"],
    ["▄▀▀▀▄", "█    ", "█    ", "█    ", "▀▄▄▄▀"],
    ["▀▀█▀▀", "  █  ", "  █  ", "  █  ", "  █  "],
];

/// The Architect mark: a rounded square (`N`) with a `>_` prompt (`W`).
const MARK: [&str; ROWS] = [
    " NNNNNNN ",
    "NNWNNNNNN",
    "NNNWNNNNN",
    "NNWNNWWNN",
    " NNNNNNN ",
];
/// The mark's navy and white, as xterm 256-colour numbers.
const MARK_NAVY: u8 = crate::ui::NAVY;
const MARK_WHITE: u8 = 231;
/// Columns of the mark and the gap after it. The banner is this much wider than the word.
pub const MARK_WIDTH: usize = 9;
const MARK_GAP: usize = 2;

const WIDTH: usize = LETTERS.len() * (GLYPH_WIDTH + 1) - 1;
/// Columns of the whole banner: the mark, the gap and the word.
pub const BANNER_WIDTH: usize = MARK_WIDTH + MARK_GAP + WIDTH;

/// A character of the banner and its colour, as an xterm 256-colour number.
/// `None` is the colour of the terminal.
pub type Cell = (char, Option<u8>);

/// The colour of the word's column `column` at `time`. The sweep starts left of
/// the word and ends right of it, so the last frame has no light on the word.
fn tone(column: usize, time: f64) -> Option<u8> {
    let head = -BAND + time / f64::from(FRAMES) * (WIDTH as f64 + 2.0 * BAND + 2.0);
    let ahead = column as f64 - head;
    if ahead > 0.0 {
        return Some(DIM);
    }
    let behind = -ahead;
    if behind >= BAND {
        return None;
    }
    let level = (1.0 - behind / BAND) * (RAMP.len() - 1) as f64;
    Some(RAMP[level.round() as usize])
}

/// One frame as rows of cells: the mark and the letters on five rows, then a
/// thin rule under the word. `time` moves the sweep. The last frame, at
/// `FRAMES`, is the settled banner. Both menus draw from this, one with ANSI
/// and one with the full-screen interface.
pub fn grid(time: f64) -> Vec<Vec<Cell>> {
    let mut rows = vec![];
    for row in 0..ROWS {
        let mut cells: Vec<Cell> = MARK[row]
            .chars()
            .map(|ch| match ch {
                'N' => ('█', Some(MARK_NAVY)),
                'W' => ('█', Some(MARK_WHITE)),
                _ => (' ', None),
            })
            .collect();
        cells.extend(vec![(' ', None); MARK_GAP]);
        let plain: String = LETTERS
            .iter()
            .map(|glyph| glyph[row])
            .collect::<Vec<_>>()
            .join(" ");
        for (column, ch) in plain.chars().enumerate() {
            if ch == ' ' {
                cells.push((' ', None));
            } else {
                cells.push((ch, tone(column, time)));
            }
        }
        rows.push(cells);
    }
    let mut rule: Vec<Cell> = vec![(' ', None); MARK_WIDTH + MARK_GAP];
    rule.extend((0..WIDTH).map(|column| ('─', Some(tone(column, time).unwrap_or(DIM)))));
    rows.push(rule);
    rows
}

/// One frame as lines with ANSI colour.
fn frame(time: f64) -> Vec<String> {
    grid(time)
        .iter()
        .enumerate()
        .map(|(row, cells)| {
            cells
                .iter()
                .map(|(ch, color)| match color {
                    None => ch.to_string(),
                    Some(color) => crate::ui::paint(*ch, *color, row < ROWS),
                })
                .collect()
        })
        .collect()
}

/// Plays the sweep, which ends on the settled word. Without a terminal, or
/// with colour off, it prints the settled word once and does not move.
pub fn play() {
    let animate =
        interactive() && colors_enabled() && std::env::var_os("INFERENCE_NO_ANIMATION").is_none();
    if !animate {
        for line in frame(f64::from(FRAMES)) {
            println!("{line}");
        }
        return;
    }
    let term = Term::stdout();
    let _ = term.hide_cursor();
    for step in 0..=FRAMES {
        let lines = frame(f64::from(step));
        if step > 0 {
            let _ = term.clear_last_lines(lines.len());
        }
        for line in &lines {
            let _ = term.write_line(line);
        }
        let _ = std::io::stdout().flush();
        std::thread::sleep(FRAME_TIME);
    }
    let _ = term.show_cursor();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settled_banner_is_the_mark_then_the_word_on_five_rows_and_a_rule() {
        let rows = grid(f64::from(FRAMES));
        assert_eq!(rows.len(), ROWS + 1);
        assert!(rows.iter().all(|row| row.len() == BANNER_WIDTH));
        let top: String = rows[0][MARK_WIDTH + MARK_GAP..]
            .iter()
            .map(|(ch, _)| *ch)
            .collect();
        assert_eq!(top, "▄▀▀▀▄ █▀▀▀▄ ▄▀▀▀▄ █   █ ▀▀█▀▀ ▀▀█▀▀ █▀▀▀▀ ▄▀▀▀▄ ▀▀█▀▀");
        assert!(
            rows[0][MARK_WIDTH + MARK_GAP..]
                .iter()
                .all(|(_, color)| color.is_none())
        );
    }

    #[test]
    fn the_word_is_dim_before_the_sweep_and_the_sweep_moves_right() {
        let start = grid(0.0);
        assert!(
            start[0][MARK_WIDTH + MARK_GAP..]
                .iter()
                .filter(|(ch, _)| *ch != ' ')
                .all(|(_, color)| *color == Some(DIM))
        );
        let lit = |time: f64| {
            grid(time)[2][MARK_WIDTH + MARK_GAP..]
                .iter()
                .position(|(ch, color)| *ch != ' ' && color.is_some() && *color != Some(DIM))
        };
        assert!(lit(10.0).is_some());
        assert!(lit(20.0) > lit(10.0));
    }
}
