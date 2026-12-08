//! The menu that `arc` shows when it gets no command, in two forms: a
//! full-screen interface and a classic list that scrolls with the terminal.
//! Both draw the same banner and offer the same things.

pub mod banner;
mod classic;
mod tui;

use crate::commands;
use crate::config::{Config, Settings};
use crate::ui::interactive;
use anyhow::Result;
use console::Term;

/// How `arc` with no command draws its menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ui {
    /// Full screen, with panes.
    Tui,
    /// One list after another, in the scrollback.
    Classic,
}

impl Ui {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "tui" | "full" | "fullscreen" => Some(Self::Tui),
            "classic" | "plain" | "menu" => Some(Self::Classic),
            _ => None,
        }
    }
}

/// The smallest terminal that the full-screen interface draws well in.
pub const MIN_COLUMNS: u16 = 80;
pub const MIN_ROWS: u16 = 24;

/// Picks the interface: the flag, then `INFERENCE_UI`, then the saved setting.
/// With none of them, the full screen when the terminal is large enough.
/// `env` is the value of `INFERENCE_UI`.
pub fn choose_ui(
    flag: Option<Ui>,
    env: Option<&str>,
    config: &Config,
    size: Option<(u16, u16)>,
) -> Ui {
    let env = env.and_then(Ui::parse);
    let saved = config.ui.as_deref().and_then(Ui::parse);
    flag.or(env).or(saved).unwrap_or(match size {
        Some((columns, rows)) if columns >= MIN_COLUMNS && rows >= MIN_ROWS => Ui::Tui,
        _ => Ui::Classic,
    })
}

/// Opens the menu in the interface that the flag, the environment or the
/// saved setting names, else the full screen when the terminal is large enough.
/// Without a terminal it prints the settings and exits.
pub async fn run(settings: &mut Settings, flag: Option<Ui>) -> Result<()> {
    if !interactive() {
        return status(settings);
    }
    let size = Term::stdout()
        .size_checked()
        .map(|(rows, columns)| (columns, rows));
    let env = std::env::var("INFERENCE_UI").ok();
    match choose_ui(flag, env.as_deref(), &settings.config, size) {
        Ui::Tui => tui::run(settings).await,
        Ui::Classic => classic::run(settings).await,
    }
}

fn status(settings: &Settings) -> Result<()> {
    println!("model  {}", settings.model());
    println!("url    {}", settings.base_url);
    println!(
        "key    {}",
        if settings.api_key.is_some() {
            "set"
        } else {
            "not set"
        }
    );
    match (&settings.config.cli_workspace, &settings.config.cli_token) {
        (Some(workspace), Some(_)) => println!(
            "token  signed in to {workspace} ({})",
            commands::scope_names(&settings.config.cli_scopes)
        ),
        _ => println!("token  none (`arc login`)"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_wins_over_the_setting_and_a_small_terminal_falls_back() {
        let saved = Config {
            ui: Some("classic".into()),
            ..Config::default()
        };
        assert_eq!(
            choose_ui(Some(Ui::Tui), None, &saved, Some((200, 60))),
            Ui::Tui
        );
        let none = Config::default();
        assert_eq!(choose_ui(None, None, &none, Some((120, 40))), Ui::Tui);
        assert_eq!(choose_ui(None, None, &none, Some((79, 40))), Ui::Classic);
        assert_eq!(choose_ui(None, None, &none, Some((120, 23))), Ui::Classic);
        assert_eq!(choose_ui(None, None, &none, None), Ui::Classic);
    }

    #[test]
    fn the_environment_sits_between_the_flag_and_the_setting() {
        let saved = Config {
            ui: Some("classic".into()),
            ..Config::default()
        };
        let big = Some((200, 60));
        assert_eq!(choose_ui(None, Some("tui"), &saved, big), Ui::Tui);
        assert_eq!(
            choose_ui(Some(Ui::Classic), Some("tui"), &saved, big),
            Ui::Classic
        );
        assert_eq!(
            choose_ui(None, Some("nonsense"), &saved, big),
            Ui::Classic,
            "an unreadable value falls through to the setting"
        );
    }
}
