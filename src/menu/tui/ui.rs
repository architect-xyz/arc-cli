//! Draws the full-screen interface. It reads the state and changes nothing.

use super::app::{App, HomeRow, SETTINGS, Screen, Sort, View, manages, setting_value, signed_in};
use super::data::Load;
use crate::commands::DEFAULT_JOB_DAYS;
use crate::commands::mcp::mcp_url;
use crate::config::{ModelSlot, Settings};
use crate::menu::banner;
use crate::models;
use crate::models::axis::{self, RANKS};
use crate::models::wizard::FILTERS;
use crate::ui::usd;
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Wrap};

const DIM: Color = Color::Indexed(245);
const FAINT: Color = Color::Indexed(240);
const LINE: Color = Color::Indexed(238);
/// An xterm 256-colour number, as the exact brand colour where the terminal shows 24-bit colour.
fn tone(number: u8) -> Color {
    match crate::ui::brand_rgb(number) {
        Some((r, g, b)) if crate::ui::truecolor() => Color::Rgb(r, g, b),
        _ => Color::Indexed(number),
    }
}

/// The Architect navy: the border of the focused pane.
fn navy() -> Color {
    tone(crate::ui::NAVY)
}

/// The accent: the Architect blue.
fn brand() -> Color {
    tone(crate::ui::BLUE)
}
const AMBER: Color = Color::Indexed(215);
const GREEN: Color = Color::Indexed(78);
/// The uptime band from 90% to 99%: the fair band of `uptimeTone` in the GUI.
const FAIR: Color = Color::Indexed(71);
const RED: Color = Color::Indexed(203);
const SELECTED: Color = Color::Indexed(236);

const NAV_WIDTH: u16 = 18;
const SETTING_LABEL: usize = 20;
const SETTING_VALUE: usize = 26;
const HEADER_HEIGHT: u16 = 3;

/// The smallest terminal where every screen draws whole. The width holds the
/// nav and a settings row with its label and value. The height holds the
/// header, the settings list with its blank line, hint and borders, and the
/// footer. Below this, `draw` shows a notice instead of the menu.
pub const MIN_WIDTH: u16 = NAV_WIDTH + 2 + 2 + SETTING_LABEL as u16 + SETTING_VALUE as u16;
pub const MIN_HEIGHT: u16 = HEADER_HEIGHT + SETTINGS.len() as u16 + 4 + 1;

pub fn fits(area: Rect) -> bool {
    area.width >= MIN_WIDTH && area.height >= MIN_HEIGHT
}

fn dim() -> Style {
    Style::new().fg(DIM)
}

fn selected() -> Style {
    Style::new().bg(SELECTED).fg(Color::White).bold()
}

fn pane(title: Line<'static>, focus: bool) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if focus { navy() } else { LINE }))
        .title(title)
}

fn heading(parts: &[&str]) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(" › ", Style::new().fg(FAINT)));
        }
        let style = if i + 1 == parts.len() {
            Style::new().bold()
        } else {
            dim()
        };
        spans.push(Span::styled((*part).to_string(), style));
    }
    spans.push(Span::raw(" "));
    Line::from(spans)
}

/// The rows of a list that fit in `height`, with the selected row in view.
fn window(len: usize, index: usize, height: usize) -> std::ops::Range<usize> {
    if height == 0 || len <= height {
        return 0..len;
    }
    let start = index.saturating_sub(height - 1).min(len - height);
    start..start + height
}

fn clip(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let head: String = text.chars().take(width.saturating_sub(1)).collect();
    format!("{head}…")
}

fn row_line(selected_row: bool, spans: Vec<Span<'static>>) -> Line<'static> {
    let mark = if selected_row { "❯ " } else { "  " };
    let mut line = Line::from(
        std::iter::once(Span::styled(mark, Style::new().fg(GREEN)))
            .chain(spans)
            .collect::<Vec<_>>(),
    );
    if selected_row {
        line = line.style(selected());
    }
    line
}

pub fn draw(frame: &mut Frame, app: &App, settings: &Settings) {
    if !fits(frame.area()) {
        too_small(frame, frame.area());
        return;
    }
    let [head, body, foot] = Layout::vertical([
        Constraint::Length(HEADER_HEIGHT),
        Constraint::Min(5),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    header(frame, head, app, settings);
    let wide = app.screen == Screen::Models && body.width >= 112;
    let columns = if wide {
        Layout::horizontal([
            Constraint::Length(NAV_WIDTH),
            Constraint::Min(30),
            Constraint::Length(42),
        ])
        .split(body)
    } else {
        Layout::horizontal([Constraint::Length(NAV_WIDTH), Constraint::Min(30)]).split(body)
    };
    nav(frame, columns[0], app);
    match app.screen {
        Screen::Home => home(frame, columns[1], app),
        Screen::Models => models_screen(frame, columns[1], app, settings),
        Screen::Workspace => workspace(frame, columns[1], app, settings),
        Screen::Keys => keys(frame, columns[1], app, settings),
        Screen::Guardrails => guardrails_screen(frame, columns[1], app, settings),
        Screen::Mcp => mcp_screen(frame, columns[1], app, settings),
        Screen::Worktrees => worktrees_screen(frame, columns[1], app),
        Screen::Settings => settings_screen(frame, columns[1], app, settings),
    }
    if wide {
        detail(frame, columns[2], app, settings);
    }
    footer(frame, foot, app, settings);
    if app.palette.is_some() {
        palette(frame, frame.area(), app, settings);
    }
    if app.provider.is_some() {
        provider_pick(frame, frame.area(), app);
    }
    if app.rank.is_some() {
        rank_pick(frame, frame.area(), app);
    }
    if app.alias.is_some() {
        alias_pick(frame, frame.area(), app);
    }
    if app.sorting.is_some() {
        sort_pick(frame, frame.area(), app);
    }
    if app.detail.is_some() {
        model_popup(frame, frame.area(), app, settings);
    }
    if app.filters.is_some() {
        filter_pane(frame, frame.area(), app);
    }
    if app.switch.is_some() {
        switch_pick(frame, frame.area(), app);
    }
}

/// The notice in place of the menu. The loop draws again on every tick, so the
/// menu comes back as soon as the window is large enough.
fn too_small(frame: &mut Frame, screen: Rect) {
    let lines = vec![
        Line::styled("Window too small", Style::new().bold()),
        Line::default(),
        Line::from(vec![
            Span::styled("need ", dim()),
            Span::raw(format!("{MIN_WIDTH}×{MIN_HEIGHT}")),
            Span::styled("  have ", dim()),
            Span::styled(
                format!("{}×{}", screen.width, screen.height),
                Style::new().fg(AMBER),
            ),
        ]),
        Line::default(),
        Line::styled("Make the window larger, or press q to quit.", dim()),
    ];
    let width = 48.min(screen.width);
    let height = 9.min(screen.height);
    let area = Rect::new(
        screen.x + (screen.width - width) / 2,
        screen.y + (screen.height - height) / 2,
        width,
        height,
    );
    let block = pane(Line::default(), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(
        Paragraph::new(lines).centered().wrap(Wrap { trim: true }),
        inner,
    );
}

fn header(frame: &mut Frame, area: Rect, app: &App, settings: &Settings) {
    let mut spans = vec![
        Span::styled(" >_ ", Style::new().bg(navy()).fg(Color::White).bold()),
        Span::raw(" "),
        Span::styled("arc", Style::new().bold()),
        Span::raw("   "),
    ];
    if let Some(label) = settings.workspace_display() {
        spans.push(Span::styled(
            clip(&label, 40),
            Style::new().fg(brand()).bold(),
        ));
        spans.push(Span::raw("   "));
    }
    if signed_in(settings) {
        match &app.balance {
            Load::Ready(b) => {
                spans.push(Span::styled("balance ", dim()));
                spans.push(Span::styled(
                    usd(b.available),
                    Style::new().fg(GREEN).bold(),
                ));
                if b.held > 0.0 {
                    spans.push(Span::styled(format!("  held {}", usd(b.held)), dim()));
                }
            }
            Load::Loading => spans.push(Span::styled("balance …", dim())),
            _ => {}
        }
    } else if settings.workspace_display().is_none() {
        spans.push(Span::styled("not signed in", Style::new().fg(AMBER)));
    }
    let (scope, color) = match &settings.layer {
        Some(_) => ("project", AMBER),
        None => ("global", GREEN),
    };
    let right = Line::from(vec![
        Span::styled("config ", dim()),
        Span::styled(scope, Style::new().fg(color).bold()),
        Span::styled("  model ", dim()),
        Span::styled(
            crate::models::name::normalize(settings.model()),
            Style::new().bold(),
        ),
        Span::raw(" "),
    ])
    .right_aligned();
    let block = pane(Line::default(), false);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(Paragraph::new(Line::from(spans)), inner);
    frame.render_widget(Paragraph::new(right), inner);
}

fn nav(frame: &mut Frame, area: Rect, app: &App) {
    let block = pane(Line::from(" arc ").style(dim()), false);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines: Vec<Line> = Screen::ALL
        .iter()
        .enumerate()
        .map(|(i, screen)| {
            let on = *screen == app.screen;
            let line = Line::from(vec![
                Span::styled(format!(" {} ", i + 1), Style::new().fg(FAINT)),
                Span::raw(screen.title()),
            ]);
            if on {
                line.style(selected())
            } else {
                line.style(dim())
            }
        })
        .collect();
    lines.push(Line::default());
    lines.push(Line::from(vec![
        Span::styled(" / ", Style::new().fg(FAINT)),
        Span::styled("Search", dim()),
    ]));
    frame.render_widget(Paragraph::new(lines), inner);
}

fn home(frame: &mut Frame, area: Rect, app: &App) {
    let block = pane(heading(&["Home"]), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines: Vec<Line> = vec![];
    let rows = app.home_rows();
    let room_for_banner = inner.height as usize
        > banner::FRAMES as usize / 3 + rows.len().min(8) + 4
        && inner.width as usize >= banner::BANNER_WIDTH;
    if room_for_banner {
        let time = f64::from(app.step.min(banner::FRAMES));
        for (r, cells) in banner::grid(time).into_iter().enumerate() {
            lines.push(Line::from(
                cells
                    .into_iter()
                    .map(|(ch, color)| match color {
                        None => Span::raw(ch.to_string()),
                        Some(c) => {
                            let style = Style::new().fg(tone(c));
                            let style = if r < 5 { style.bold() } else { style.dim() };
                            Span::styled(ch.to_string(), style)
                        }
                    })
                    .collect::<Vec<_>>(),
            ));
        }
        lines.push(Line::styled(
            "The auction exchange for LLM inference",
            dim(),
        ));
        lines.push(Line::default());
    }
    let used = lines.len();
    let height = (inner.height as usize).saturating_sub(used + 2);
    let range = window(rows.len(), app.index, height);
    let mut started_tools = false;
    let name_width = rows
        .iter()
        .filter_map(|row| match row {
            HomeRow::Tool(tool, _) => Some(tool.name.chars().count()),
            HomeRow::Resume(..) => None,
        })
        .max()
        .unwrap_or(0)
        + 2;
    for i in range {
        let on = i == app.index;
        match &rows[i] {
            HomeRow::Resume(tool, hint) => lines.push(row_line(
                on,
                vec![
                    Span::styled(
                        format!("{} {}", tool.caps.resume_verb(), tool.name),
                        Style::new().bold(),
                    ),
                    Span::styled(format!("   {hint}"), dim()),
                ],
            )),
            HomeRow::Tool(tool, installed) => {
                if !started_tools {
                    lines.push(Line::default());
                    lines.push(Line::styled("  Start an agent", dim()));
                    started_tools = true;
                }
                let state = if *installed {
                    Span::styled("✓ installed", Style::new().fg(GREEN))
                } else {
                    Span::styled(
                        format!(
                            "not installed · {}",
                            tool.install().unwrap_or("see its documentation")
                        ),
                        Style::new().fg(FAINT),
                    )
                };
                lines.push(row_line(
                    on,
                    vec![Span::raw(format!("{:<name_width$}", tool.name)), state],
                ));
            }
        }
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

const UPTIME_WIDTH: usize = 11;
const OK_WIDTH: usize = 5;

/// The optional columns of the model table that fit in a width. A narrow
/// terminal drops them in order, so the columns that say the most stay.
struct ModelColumns {
    uptime: bool,
    cache_write: bool,
    cache_read: bool,
    offers: bool,
}

impl ModelColumns {
    /// The shortest name that still tells two models apart.
    const NAME: usize = 24;

    fn width(&self) -> usize {
        2 + 8
            + 9
            + 7
            + if self.cache_read { 8 } else { 0 }
            + if self.cache_write { 8 } else { 0 }
            + if self.offers { 8 } else { 0 }
            + if self.uptime { UPTIME_WIDTH } else { 0 }
    }

    /// `fixed` is the width of the columns that are never dropped, such as the key mark.
    fn fit(width: usize, fixed: usize) -> Self {
        let mut cols = Self {
            uptime: true,
            cache_write: true,
            cache_read: true,
            offers: true,
        };
        for drop in [
            |c: &mut Self| c.uptime = false,
            |c: &mut Self| c.cache_write = false,
            |c: &mut Self| c.cache_read = false,
            |c: &mut Self| c.offers = false,
        ] {
            if cols.width() + fixed + Self::NAME > width {
                drop(&mut cols);
            }
        }
        cols
    }
}

/// One bar for each recent day, taller and greener as more probes answered,
/// then the share over all of them. A day without probes is a faint dot.
///
/// The bands are the GUI's (`uptimeTone`): 99% or more is good, 90% or more is
/// fair, 50% or more is a warning, and below that is bad. A terminal has four
/// colours here, so one band takes each.
fn uptime_spans(m: &super::data::ModelRow) -> Vec<Span<'static>> {
    let Some(average) = m.uptime else {
        return vec![Span::styled(format!("{:>UPTIME_WIDTH$}", "—"), dim())];
    };
    let mut spans = vec![Span::raw(" ")];
    for day in m.uptime_days {
        spans.push(match day {
            None => Span::styled("·", Style::new().fg(FAINT)),
            Some(u) => {
                let tone = match u {
                    u if u >= 0.99 => GREEN,
                    u if u >= 0.9 => FAIR,
                    u if u >= 0.5 => AMBER,
                    _ => RED,
                };
                let level = ((u * 7.0).round() as usize).min(7);
                Span::styled(
                    ["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"][level],
                    Style::new().fg(tone),
                )
            }
        });
    }
    spans.push(Span::styled(
        format!(" {:>6}", format!("{:.1}%", average * 100.0)),
        dim(),
    ));
    spans
}

fn message(frame: &mut Frame, inner: Rect, lines: Vec<Line<'static>>) {
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn window_text(tokens: u64) -> String {
    models::tokens(tokens)
}

/// Whether `id` is the saved model that a pick on the Models screen replaces.
fn is_picked(app: &App, settings: &Settings, id: &str) -> bool {
    let saved = app.picked(settings);
    !saved.is_empty() && (id == saved || id.replace('/', ".") == saved)
}

fn models_screen(frame: &mut Frame, area: Rect, app: &App, settings: &Settings) {
    let filter = app.effective.as_deref();
    let saved = settings.config.model_filter.as_deref();
    let title = match app.models.ready() {
        Some(_) => {
            let shown = app.sorted_models();
            let eligible = app
                .guardrails
                .ready()
                .map(|g| shown.iter().filter(|m| g.refusal(m).is_none()).count());
            match eligible {
                Some(n) => format!(
                    "{} shown · {n} eligible first · by {} · {}",
                    shown.len(),
                    app.sort.label(),
                    app.view.label()
                ),
                None => format!(
                    "{} shown · by {} · {}",
                    shown.len(),
                    app.sort.label(),
                    app.view.label()
                ),
            }
        }
        None => "loading".to_string(),
    };
    let title = match app.pick_for {
        ModelSlot::Primary => title,
        slot => format!("picking the {} · {title}", slot.noun()),
    };
    let block = pane(
        Line::from(vec![
            Span::raw(" Models "),
            Span::styled(format!("· {title} "), dim()),
        ]),
        true,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    match &app.models {
        Load::Idle | Load::Loading => {
            return message(frame, inner, vec![Line::styled("Reading the book…", dim())]);
        }
        Load::Failed(e) => {
            return message(
                frame,
                inner,
                vec![
                    Line::styled(
                        format!("Could not read the models: {e}"),
                        Style::new().fg(RED),
                    ),
                    Line::styled("Press r to try again.", dim()),
                ],
            );
        }
        Load::Ready(_) => {}
    }
    let rows = app.sorted_models();
    let guards = app.guardrails.ready();
    let ok_width = if guards.is_some() { OK_WIDTH } else { 0 };
    let cols = ModelColumns::fit(inner.width as usize, ok_width);
    let widest = if app.view == View::Flat { 52 } else { 34 };
    let name_width = (inner.width as usize)
        .saturating_sub(cols.width() + ok_width)
        .clamp(12, widest);
    let mut header = format!("  {:<name_width$}", "name");
    if guards.is_some() {
        header += &format!("{:>OK_WIDTH$}", "key");
    }
    header += &format!("{:>8}{:>9}", "context", "out $/M");
    if cols.cache_read {
        header += &format!("{:>8}", "cache r");
    }
    if cols.cache_write {
        header += &format!("{:>8}", "cache w");
    }
    header += &format!("{:>7}", "score");
    if cols.offers {
        header += &format!("{:>8}", "offers");
    }
    if cols.uptime {
        header += &format!("{:>UPTIME_WIDTH$}", "uptime");
    }
    let mut lines = vec![Line::styled(header, Style::new().fg(FAINT))];
    let range = window(
        rows.len(),
        app.index,
        (inner.height as usize).saturating_sub(2),
    );
    for i in range {
        let m = rows[i];
        let default = is_picked(app, settings, &m.id);
        let tag = if m.byok { " byok" } else { "" };
        let dot = if default { " ●" } else { "" };
        let base = clip(&m.id, name_width.saturating_sub(2 + tag.len()));
        let pad = name_width.saturating_sub(base.chars().count() + tag.len() + dot.chars().count());
        let price = m.out_price.map_or("—".to_string(), |p| format!("{p:.2}"));
        let rate = |r: Option<f64>| r.map_or("—".to_string(), |r| format!("{r:.2}"));
        let (cache_read, cache_write) = (rate(m.cache_read), rate(m.cache_write));
        let score = m.score.map_or("—".to_string(), |s| format!("{s:.0}"));
        let offers = if m.kind == "router" {
            "router".to_string()
        } else {
            m.offers.to_string()
        };
        let mut cells = vec![
            Span::raw(base),
            Span::styled(tag, Style::new().fg(GREEN)),
            Span::raw(format!("{dot}{}", " ".repeat(pad))),
        ];
        if let Some(g) = guards {
            cells.push(match g.refusal(m) {
                None => Span::styled(format!("{:>OK_WIDTH$}", "✓"), Style::new().fg(GREEN)),
                Some(_) => Span::styled(format!("{:>OK_WIDTH$}", "✗"), Style::new().fg(RED)),
            });
        }
        cells.extend([
            Span::styled(format!("{:>8}", window_text(m.window)), dim()),
            Span::styled(format!("{price:>9}"), Style::new().fg(AMBER)),
        ]);
        if cols.cache_read {
            cells.push(Span::styled(
                format!("{cache_read:>8}"),
                Style::new().fg(AMBER),
            ));
        }
        if cols.cache_write {
            cells.push(Span::styled(
                format!("{cache_write:>8}"),
                Style::new().fg(AMBER),
            ));
        }
        cells.push(Span::raw(format!("{score:>7}")));
        if cols.offers {
            cells.push(Span::styled(format!("{offers:>8}"), dim()));
        }
        if cols.uptime {
            cells.extend(uptime_spans(m));
        }
        lines.push(row_line(i == app.index, cells));
    }
    if let Some(filter) = filter {
        lines.push(Line::styled(
            if Some(filter) == saved {
                format!("  agents see only models that pass {filter}")
            } else {
                format!("  showing models that pass {filter}; s saves it for agents")
            },
            dim(),
        ));
    }
    let own = rows.iter().filter(|m| m.byok).count();
    if let Some(hint) = crate::models::picker::byok_hint(filter, own) {
        lines.push(Line::styled(format!("  {hint}"), Style::new().fg(AMBER)));
    }
    match &app.guardrails {
        Load::Failed(e) => lines.push(Line::styled(
            format!("  could not read the guardrails: {e}"),
            Style::new().fg(RED),
        )),
        Load::Ready(_) => {}
        _ if !signed_in(settings) => lines.push(Line::styled(
            "  sign in to see which models your guardrails allow",
            dim(),
        )),
        _ => {}
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn kv(label: &str, value: Span<'static>) -> Line<'static> {
    Line::from(vec![Span::styled(format!("{label:<10}"), dim()), value])
}

fn detail(frame: &mut Frame, area: Rect, app: &App, settings: &Settings) {
    let rows = app.sorted_models();
    let Some(m) = rows.get(app.index) else {
        frame.render_widget(pane(Line::default(), false), area);
        return;
    };
    let block = pane(Line::from(format!(" {} ", clip(&m.id, 30))).bold(), false);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let is_default = is_picked(app, settings, &m.id);
    let mut lines = vec![
        kv("kind", Span::raw(m.kind)),
        kv("context", Span::raw(window_text(m.window))),
        kv(
            "out price",
            Span::styled(
                m.out_price
                    .map_or("per request".to_string(), |p| format!("${p:.2} per M")),
                Style::new().fg(AMBER),
            ),
        ),
        kv(
            "score",
            Span::raw(
                m.score
                    .map_or("—".to_string(), |s| format!("{s:.0} of 100")),
            ),
        ),
    ];
    if m.kind == "model" {
        lines.push(kv(
            "offers",
            Span::raw(format!("{} from {} providers", m.offers, m.providers)),
        ));
    }
    if let Some(maker) = &m.maker {
        lines.push(kv("made by", Span::raw(maker.clone())));
    }
    if let Some(g) = app.guardrails.ready() {
        lines.push(match g.refusal(m) {
            None => kv("your key", Span::styled("eligible", Style::new().fg(GREEN))),
            Some(why) => kv(
                "your key",
                Span::styled(format!("not eligible: {why}"), Style::new().fg(RED)),
            ),
        });
    }
    lines.push(Line::default());
    lines.push(if is_default {
        Line::styled(format!("● {}", app.pick_for.noun()), Style::new().fg(GREEN))
    } else {
        Line::styled(
            format!(
                "Enter chooses a ranking, then makes this the {}.",
                app.pick_for.noun()
            ),
            dim(),
        )
    });
    lines.push(Line::default());
    if m.kind == "router" {
        lines.push(Line::styled(
            "A router model buys each request on the offer that its ranking prefers. `Settings › Ranking` changes the ranking.",
            dim(),
        ));
    }
    let used = lines.len() as u16 + 2;
    lines.extend(provider_lines(
        m,
        inner.width as usize,
        (inner.height.saturating_sub(used)) as usize,
    ));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

/// The providers of a model with the price of each, cheapest first, as many as
/// fit in `room` lines.
fn provider_lines(m: &super::data::ModelRow, width: usize, room: usize) -> Vec<Line<'static>> {
    if m.offer_list.is_empty() || room < 3 {
        return vec![];
    }
    let name = width.saturating_sub(15).max(8);
    let mut lines = vec![Line::styled(
        format!("{:<name$}{:>7}{:>8}", "provider", "in $/M", "out $/M"),
        Style::new().fg(FAINT),
    )];
    let show = if m.offer_list.len() < room {
        m.offer_list.len()
    } else {
        room - 2
    };
    let rate = |r: Option<f64>| r.map_or("—".to_string(), |r| format!("{r:.2}"));
    for offer in m.offer_list.iter().take(show) {
        let tag = offer.tag();
        let label = clip(&offer.name, name.saturating_sub(tag.chars().count()));
        let pad = name.saturating_sub(label.chars().count() + tag.chars().count());
        lines.push(Line::from(vec![
            Span::raw(label),
            Span::styled(tag, Style::new().fg(GREEN)),
            Span::raw(" ".repeat(pad)),
            Span::styled(format!("{:>7}", rate(offer.input)), Style::new().fg(AMBER)),
            Span::styled(format!("{:>8}", rate(offer.output)), Style::new().fg(AMBER)),
        ]));
    }
    if show < m.offer_list.len() {
        lines.push(Line::styled(
            format!("+{} more, d shows all", m.offer_list.len() - show),
            dim(),
        ));
    }
    lines
}

/// A box over the screen, `width` by `height` at most, near the top.
fn popup_area(screen: Rect, width: u16, height: u16) -> Rect {
    let width = screen.width.min(width);
    let height = screen.height.saturating_sub(2).min(height).max(3);
    Rect::new(
        screen.x + screen.width.saturating_sub(width) / 2,
        screen.y + 1.min(screen.height.saturating_sub(height)),
        width,
        height.min(screen.height),
    )
}

/// Everything the table and the side pane show about the model under the
/// cursor, with each offer in full.
fn model_popup(frame: &mut Frame, screen: Rect, app: &App, settings: &Settings) {
    let Some(scroll) = app.detail else { return };
    let rows = app.sorted_models();
    let Some(m) = rows.get(app.index) else { return };
    let area = popup_area(screen, 96, screen.height);
    frame.render_widget(Clear, area);
    let block = pane(
        Line::from(format!(" {} ", clip(&m.id, area.width as usize - 4))).bold(),
        true,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [body, hint] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(inner);
    let rate = |r: Option<f64>| r.map_or("—".to_string(), |r| format!("{r:.2}"));
    let mut lines = vec![
        kv("kind", Span::raw(m.kind)),
        kv("context", Span::raw(window_text(m.window))),
        kv(
            "score",
            Span::raw(m.score.map_or("—".into(), |s| format!("{s:.0} of 100"))),
        ),
    ];
    if let Some(maker) = &m.maker {
        lines.push(kv("made by", Span::raw(maker.clone())));
    }
    if m.kind == "model" {
        lines.push(kv(
            "offers",
            Span::raw(format!("{} from {} providers", m.offers, m.providers)),
        ));
    }
    lines.push(kv(
        "out price",
        Span::styled(
            m.out_price
                .map_or("per request".to_string(), |p| format!("from ${p:.2} per M")),
            Style::new().fg(AMBER),
        ),
    ));
    lines.push(kv(
        "cache",
        Span::styled(
            format!(
                "read {} · write {}",
                rate(m.cache_read),
                rate(m.cache_write)
            ),
            Style::new().fg(AMBER),
        ),
    ));
    lines.push(kv(
        "uptime",
        Span::raw(m.uptime.map_or("—".to_string(), |u| {
            format!("{:.1}% over 3 days", u * 100.0)
        })),
    ));
    if let Some(g) = app.guardrails.ready() {
        lines.push(match g.refusal(m) {
            None => kv("your key", Span::styled("eligible", Style::new().fg(GREEN))),
            Some(why) => kv(
                "your key",
                Span::styled(format!("not eligible: {why}"), Style::new().fg(RED)),
            ),
        });
    }
    if is_picked(app, settings, &m.id) {
        lines.push(Line::styled(
            format!("● {}", app.pick_for.noun()),
            Style::new().fg(GREEN),
        ));
    }
    lines.push(Line::default());
    if m.offer_list.is_empty() {
        lines.push(Line::styled(
            "The book lists no offers for this name.",
            dim(),
        ));
    } else {
        let name = (body.width as usize)
            .saturating_sub(10 + 7 + 8 + 8 + 8 + 5)
            .max(16);
        lines.push(Line::styled(
            format!(
                "{:<name$}{:>10}{:>7}{:>8}{:>8}{:>8}",
                "offer", "region", "in", "out", "cache r", "cache w"
            ),
            Style::new().fg(FAINT),
        ));
        for offer in &m.offer_list {
            let tag = offer.tag();
            let label = clip(&offer.deployment, name.saturating_sub(tag.chars().count()));
            let pad = name.saturating_sub(label.chars().count() + tag.chars().count());
            lines.push(Line::from(vec![
                Span::raw(label),
                Span::styled(tag, Style::new().fg(GREEN)),
                Span::raw(" ".repeat(pad)),
                Span::styled(format!("{:>10}", clip(&offer.region, 9)), dim()),
                Span::styled(format!("{:>7}", rate(offer.input)), Style::new().fg(AMBER)),
                Span::styled(format!("{:>8}", rate(offer.output)), Style::new().fg(AMBER)),
                Span::styled(
                    format!("{:>8}", rate(offer.cache_read)),
                    Style::new().fg(AMBER),
                ),
                Span::styled(
                    format!("{:>8}", rate(offer.cache_write)),
                    Style::new().fg(AMBER),
                ),
            ]));
        }
        lines.push(Line::default());
        lines.push(Line::styled(
            "Rates are USD per million tokens. Name an offer as shown to pick that provider.",
            dim(),
        ));
        if m.offer_list.iter().any(|o| o.tag() == " byok→market") {
            lines.push(Line::styled(
                "byok→market: a job that your cloud cannot serve moves to a market offer. Set the cloud's routing policy to fail to stop that.",
                Style::new().fg(AMBER),
            ));
        }
    }
    let max = lines.len().saturating_sub(body.height as usize);
    frame.render_widget(
        Paragraph::new(lines).scroll((scroll.min(max) as u16, 0)),
        body,
    );
    frame.render_widget(
        Paragraph::new(Line::styled("↑↓ scroll · esc or d closes", dim())),
        hint,
    );
}

/// The filter editor: the list of filters, or the list of values of one.
fn filter_pane(frame: &mut Frame, screen: Rect, app: &App) {
    let Some(pane_state) = &app.filters else {
        return;
    };
    let area = popup_area(screen, 84, screen.height);
    frame.render_widget(Clear, area);
    let editing = pane_state.picker.as_ref();
    let title = match editing {
        Some(picker) => FILTERS[picker.filter].label.to_string(),
        None => "Filters".to_string(),
    };
    let block = pane(
        Line::from(vec![
            Span::raw(format!(" {title} ")),
            Span::styled(
                if editing.is_none() && pane_state.changed() {
                    "· unsaved ".to_string()
                } else {
                    "· what coding agents can see ".to_string()
                },
                dim(),
            ),
        ]),
        true,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [body, note, hint] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);
    let mut lines: Vec<Line<'static>> = vec![];
    let (len, at, hints) = match editing {
        None => {
            for (i, f) in FILTERS.iter().enumerate() {
                let value = pane_state
                    .values
                    .get(f.key)
                    .map_or(Span::styled("any", dim()), |v| {
                        Span::styled(clip(v, 36), Style::new().bold())
                    });
                lines.push(row_line(
                    i == pane_state.index,
                    vec![Span::raw(format!("{:<40}", f.label)), value],
                ));
            }
            (
                FILTERS.len(),
                pane_state.index,
                "↑↓ move · enter edit · x clear all · s save · esc close",
            )
        }
        Some(picker) => {
            let shown = picker.visible();
            lines.push(Line::from(vec![
                Span::styled("search › ", dim()),
                Span::raw(picker.query.clone()),
                Span::styled("▏", Style::new().fg(brand())),
            ]));
            for (i, item) in shown.iter().enumerate() {
                let mark = if picker.multi {
                    if picker.chosen.contains(&item.value) {
                        "[x] "
                    } else {
                        "[ ] "
                    }
                } else if picker.chosen.contains(&item.value)
                    || (picker.chosen.is_empty() && item.value.is_empty())
                {
                    "● "
                } else {
                    "  "
                };
                lines.push(row_line(
                    i == picker.index,
                    vec![Span::raw(format!("{mark}{}", item.label))],
                ));
            }
            if shown.is_empty() {
                lines.push(Line::styled("  nothing matches", dim()));
            }
            (
                lines.len(),
                picker.index + 1,
                if picker.multi {
                    "type to search · enter toggles · esc applies"
                } else {
                    "type to search · enter picks · esc cancels"
                },
            )
        }
    };
    let height = body.height as usize;
    let head = usize::from(editing.is_some());
    let range = window(
        len.saturating_sub(head),
        at.saturating_sub(head),
        height - head.min(height),
    );
    let visible: Vec<Line<'static>> = lines
        .iter()
        .take(head)
        .cloned()
        .chain(
            lines
                .iter()
                .skip(head + range.start)
                .take(range.len())
                .cloned(),
        )
        .collect();
    frame.render_widget(Paragraph::new(visible), body);
    if let Some(text) = &pane_state.note {
        frame.render_widget(
            Paragraph::new(Line::styled(
                clip(text, note.width as usize),
                Style::new().fg(AMBER),
            )),
            note,
        );
    }
    frame.render_widget(Paragraph::new(Line::styled(hints, dim())), hint);
}

fn gate(frame: &mut Frame, inner: Rect, keys: bool) {
    gate_with(frame, inner, keys, None)
}

fn gate_with(frame: &mut Frame, inner: Rect, keys: bool, why: Option<&'static str>) {
    let (head, why) = if let Some(why) = why {
        ("This needs a browser sign-in", why)
    } else if keys {
        (
            "Managing keys needs a browser sign-in",
            "Your saved key places jobs. A browser sign-in makes a token for keys, and you choose how long it lasts there.",
        )
    } else {
        (
            "This needs a browser sign-in",
            "Balance and usage belong to your workspace. Your saved key only places jobs.",
        )
    };
    message(
        frame,
        inner,
        vec![
            Line::from(vec![
                Span::styled("● ", Style::new().fg(AMBER)),
                Span::styled(head, Style::new().bold()),
            ]),
            Line::styled(why, dim()),
            Line::default(),
            Line::from(vec![
                Span::styled(" Enter ", Style::new().bg(brand()).fg(Color::White).bold()),
                Span::styled("  sign in now. You come back to this screen.", dim()),
            ]),
        ],
    );
}

fn workspace(frame: &mut Frame, area: Rect, app: &App, settings: &Settings) {
    let when = if app.days == 1 {
        "today".to_string()
    } else {
        format!("{} days", app.days)
    };
    let block = pane(heading(&["Workspace", "Usage", &when]), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if !signed_in(settings) {
        return gate(frame, inner, false);
    }
    let mut lines: Vec<Line> = vec![];
    match &app.balance {
        Load::Ready(b) => {
            lines.push(Line::from(vec![
                Span::styled("available ", dim()),
                Span::styled(
                    format!("{:<10}", usd(b.available)),
                    Style::new().fg(GREEN).bold(),
                ),
                Span::styled("held ", dim()),
                Span::raw(format!("{:<9}", usd(b.held))),
                Span::styled("deposited ", dim()),
                Span::raw(format!("{:<10}", usd(b.deposited))),
                Span::styled("spent ", dim()),
                Span::raw(usd(b.spent)),
            ]));
        }
        Load::Failed(e) => lines.push(Line::styled(format!("Balance: {e}"), Style::new().fg(RED))),
        _ => lines.push(Line::styled("Reading the balance…", dim())),
    }
    lines.push(Line::default());
    match &app.usage {
        Load::Ready(u) => {
            lines.push(Line::from(vec![
                Span::raw(format!(
                    "{} jobs, {} in, {} out, ",
                    u.jobs, u.tokens_in, u.tokens_out
                )),
                Span::styled(usd(u.charged_usd), Style::new().fg(AMBER).bold()),
                Span::styled("  ← → change the days", dim()),
            ]));
            let max = u.models.iter().map(|m| m.charged_usd).fold(0.0, f64::max);
            for m in u.models.iter().take(6) {
                let bar = if max > 0.0 {
                    ((m.charged_usd / max) * 24.0).ceil() as usize
                } else {
                    0
                };
                lines.push(Line::from(vec![
                    Span::raw(format!("  {:<24}", clip(&m.model, 23))),
                    Span::styled(format!("{:>6} ", m.jobs), dim()),
                    Span::styled(
                        format!("{:>9} ", usd(m.charged_usd)),
                        Style::new().fg(AMBER),
                    ),
                    Span::styled("▮".repeat(bar), Style::new().fg(brand())),
                ]));
            }
        }
        Load::Failed(e) => lines.push(Line::styled(format!("Usage: {e}"), Style::new().fg(RED))),
        _ => lines.push(Line::styled("Reading the usage…", dim())),
    }
    lines.push(Line::default());
    lines.push(Line::styled("Recent jobs", dim()));
    match &app.jobs {
        Load::Ready(jobs) if jobs.is_empty() => {
            lines.push(Line::styled(
                format!("  No jobs in the last {DEFAULT_JOB_DAYS} days."),
                dim(),
            ));
        }
        Load::Ready(jobs) => {
            let used = lines.len();
            let height = (inner.height as usize).saturating_sub(used);
            for i in window(jobs.len(), app.index, height) {
                let j = &jobs[i];
                lines.push(row_line(
                    i == app.index,
                    vec![
                        Span::raw(format!("{:<26}", clip(j.model(), 25))),
                        Span::styled(
                            format!("{:>9}  ", usd(j.buyer_charge_usd)),
                            Style::new().fg(AMBER),
                        ),
                        Span::styled(
                            j.created_at.get(..16).unwrap_or("").replace('T', " "),
                            dim(),
                        ),
                        Span::styled(format!("  {}", j.outcome), dim()),
                    ],
                ));
            }
        }
        Load::Failed(e) => lines.push(Line::styled(format!("  {e}"), Style::new().fg(RED))),
        _ if settings.api_key.is_none() => {
            lines.push(Line::styled("  Save an API key to list jobs.", dim()));
        }
        _ => lines.push(Line::styled("  Reading the jobs…", dim())),
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn keys(frame: &mut Frame, area: Rect, app: &App, settings: &Settings) {
    let block = pane(heading(&["API keys", "List"]), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if !manages(settings) {
        return gate(frame, inner, true);
    }
    match &app.keys {
        Load::Ready(_) => {}
        Load::Failed(e) => {
            return message(
                frame,
                inner,
                vec![Line::styled(e.clone(), Style::new().fg(RED))],
            );
        }
        _ => return message(frame, inner, vec![Line::styled("Reading the keys…", dim())]),
    }
    let keys = app.active_keys();
    if keys.is_empty() {
        return message(
            frame,
            inner,
            vec![Line::styled("No keys. Press n to make one.", dim())],
        );
    }
    let mut lines = vec![Line::styled(
        format!(
            "  {:<18}{:<12}{:<20}{:<12}{:>9}",
            "name", "scope", "limit", "last used", "spent"
        ),
        Style::new().fg(FAINT),
    )];
    for i in window(
        keys.len(),
        app.index,
        (inner.height as usize).saturating_sub(1),
    ) {
        let k = keys[i];
        let limit = match (k.spend_limit_usd, &k.spend_limit_period) {
            (Some(l), Some(p)) => format!("{}/{p}", usd(l)),
            (Some(l), None) => usd(l),
            _ => "none".to_string(),
        };
        let used = k
            .last_used_at
            .as_deref()
            .and_then(|t| t.get(..10))
            .unwrap_or("never");
        lines.push(row_line(
            i == app.index,
            vec![
                Span::raw(format!("{:<18}", clip(&k.name, 17))),
                Span::styled(format!("{:<12}", k.permissions.label()), dim()),
                Span::raw(format!("{limit:<20}")),
                Span::styled(format!("{used:<12}"), dim()),
                Span::styled(format!("{:>9}", usd(k.spend_usd)), Style::new().fg(AMBER)),
            ],
        ));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn guardrails_screen(frame: &mut Frame, area: Rect, app: &App, settings: &Settings) {
    let block = pane(heading(&["Guardrails", "Your key"]), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if !signed_in(settings) {
        return gate_with(
            frame,
            inner,
            false,
            Some("Guardrails belong to your workspace. They limit what each key can buy."),
        );
    }
    let guards = match &app.guardrails {
        Load::Ready(g) => g,
        Load::Failed(e) => {
            return message(
                frame,
                inner,
                vec![
                    Line::styled(e.clone(), Style::new().fg(RED)),
                    Line::styled("Press r to try again.", dim()),
                ],
            );
        }
        _ => {
            return message(
                frame,
                inner,
                vec![Line::styled("Reading the guardrails…", dim())],
            );
        }
    };
    let key = match (&guards.key_id, &settings.api_key) {
        (Some(id), _) => format!("{id} has its own guardrail"),
        (None, Some(_)) => "no guardrail is assigned to the saved key".to_string(),
        (None, None) => "no API key is saved".to_string(),
    };
    let applicable = guards.applicable();
    let mut all: Vec<&crate::api::Guardrail> = guards.list.inherited.iter().collect();
    all.extend(guards.list.guardrails.iter());
    if all.is_empty() {
        return message(
            frame,
            inner,
            vec![
                Line::styled("This workspace has no guardrails.", dim()),
                Line::styled(key, dim()),
            ],
        );
    }
    let list_height = (all.len() as u16 + 2).min(inner.height.saturating_sub(4).max(3));
    let [top, bottom] =
        Layout::vertical([Constraint::Length(list_height), Constraint::Min(0)]).areas(inner);
    let mut lines = vec![Line::styled(
        format!("  {:<28}{:<14}{}", "name", "covers", key),
        Style::new().fg(FAINT),
    )];
    let at = app.index.min(all.len() - 1);
    for i in window(all.len(), at, (top.height as usize).saturating_sub(1)) {
        let g = all[i];
        let source = applicable
            .iter()
            .find(|(a, _)| a.id == g.id)
            .map(|(_, s)| s.label());
        let covers = match source {
            Some(label) => Span::styled(format!("{label:<14}"), Style::new().fg(GREEN)),
            None => Span::styled(format!("{:<14}", "other keys"), dim()),
        };
        let mut name = clip(&g.name, 26);
        if g.is_default {
            name += " ●";
        }
        lines.push(row_line(
            i == at,
            vec![Span::raw(format!("{name:<28}")), covers],
        ));
    }
    frame.render_widget(Paragraph::new(lines), top);
    let g = all[at];
    let mut detail = vec![Line::styled(
        clip(&g.name, bottom.width as usize),
        Style::new().bold(),
    )];
    if let Some(text) = &g.description {
        detail.push(Line::styled(text.clone(), dim()));
    }
    for (label, value) in super::eligibility::rule_lines(&g.rules) {
        detail.push(rule(&label, Span::raw(value)));
    }
    for (label, budget) in [
        ("budget", &g.budget),
        ("end user", &g.end_user_budget),
        ("workspaces", &g.workspace_budget),
    ] {
        if let Some(b) = budget {
            detail.push(kv(
                label,
                Span::styled(
                    format!("{} per {}", usd(b.amount_usd), b.period),
                    Style::new().fg(AMBER),
                ),
            ));
        }
    }
    for (label, value) in [("rate limits", &g.limits), ("content", &g.content)] {
        for (name, text) in super::eligibility::rule_lines(value) {
            detail.push(rule(label, Span::raw(format!("{name}: {text}"))));
        }
    }
    if detail.len() == 1 {
        detail.push(Line::styled("No rules: it limits nothing.", dim()));
    }
    frame.render_widget(Paragraph::new(detail).wrap(Wrap { trim: false }), bottom);
}

fn rule(label: &str, value: Span<'static>) -> Line<'static> {
    Line::from(vec![Span::styled(format!("{label:<18}"), dim()), value])
}

fn mcp_screen(frame: &mut Frame, area: Rect, app: &App, settings: &Settings) {
    let block = pane(heading(&["MCP"]), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines = vec![
        Line::styled(
            "  Give an agent the tools of the exchange: models, the book, quotes, balance.",
            dim(),
        ),
        Line::styled(format!("  {}", mcp_url(&settings.base_url)), dim()),
        Line::default(),
    ];
    for (i, row) in app.mcp.iter().enumerate() {
        let (state, color) = if row.added {
            ("connected", GREEN)
        } else if row.installed {
            ("not connected", AMBER)
        } else {
            ("not found", FAINT)
        };
        lines.push(row_line(
            i == app.index,
            vec![
                Span::raw(format!("{:<14}", row.client.label())),
                Span::styled(format!("{state:<16}"), Style::new().fg(color)),
                Span::styled(format!("arc mcp {}", row.client.word()), dim()),
            ],
        ));
    }
    lines.push(Line::default());
    lines.push(Line::styled(
        "  Enter connects the agent. It signs in with the browser on its first call.",
        dim(),
    ));
    lines.push(Line::styled(
        "  s connects it with your saved key instead, for an agent that cannot sign in.",
        dim(),
    ));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn settings_screen(frame: &mut Frame, area: Rect, app: &App, settings: &Settings) {
    let block = pane(heading(&["Settings"]), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let project = settings.layer.as_ref().map(|layer| layer.current());
    let mut lines: Vec<Line> = SETTINGS
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let on = i == app.index;
            let faint = if on {
                Style::new()
            } else {
                Style::new().fg(FAINT)
            };
            let arrows = if s.choices.is_empty() { "  " } else { "◂▸" };
            row_line(
                on,
                vec![
                    Span::raw(format!("{:<SETTING_LABEL$}", s.label)),
                    Span::styled(
                        format!(
                            "{:<SETTING_VALUE$}",
                            clip(&setting_value(settings, s.key), SETTING_VALUE - 1)
                        ),
                        if on {
                            Style::new().bold()
                        } else {
                            Style::new().fg(AMBER)
                        },
                    ),
                    Span::styled(format!("{arrows} "), faint),
                    Span::styled(
                        if project
                            .as_ref()
                            .is_some_and(|project| crate::options::sets_project(project, s.key))
                        {
                            "[project] "
                        } else {
                            ""
                        },
                        Style::new().fg(AMBER),
                    ),
                    Span::styled(s.hint, faint),
                ],
            )
        })
        .collect();
    lines.push(Line::default());
    lines.push(Line::styled(
        "  ← → change a value. It saves as you go.",
        dim(),
    ));
    lines.push(Line::default());
    lines.extend(config_lines(
        settings,
        project.as_ref(),
        app.trust,
        inner.width as usize,
    ));
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Which files the settings come from, and what the project file adds.
fn config_lines(
    settings: &Settings,
    project: Option<&crate::config::Project>,
    trust: Option<bool>,
    width: usize,
) -> Vec<Line<'static>> {
    let room = width.saturating_sub(20);
    let mut lines = vec![];
    let (Some(layer), Some(project)) = (&settings.layer, project) else {
        lines.push(rule(
            "  Using",
            Span::styled("global settings", Style::new().fg(GREEN)),
        ));
        lines.push(rule(
            "  File",
            Span::raw(clip(&settings.path.display().to_string(), room)),
        ));
        lines.push(Line::styled(
            "  p saves these settings to .arc/config.toml here, for this project.",
            dim(),
        ));
        return lines;
    };
    lines.push(rule(
        "  Using",
        Span::styled("project over global", Style::new().fg(AMBER)),
    ));
    lines.push(rule(
        "  Project file",
        Span::raw(clip(&layer.path.display().to_string(), room)),
    ));
    lines.push(rule(
        "  Global file",
        Span::raw(clip(&settings.path.display().to_string(), room)),
    ));
    let or_none = |value: Option<String>| value.unwrap_or_else(|| "none".to_string());
    if let Some(tool) = &project.tool {
        lines.push(rule(
            "  Starts",
            Span::raw(format!("{tool} (arc with no command)")),
        ));
    }
    if let Some(workspace) = &project.workspace {
        lines.push(rule(
            "  Workspace",
            Span::raw(format!("{workspace} (pinned)")),
        ));
    }
    if let Some(worktree) = &project.worktree {
        let on = worktree.enabled.unwrap_or(false);
        lines.push(rule(
            "  Worktrees",
            Span::raw(if on {
                "on for every run"
            } else {
                "on with --worktree"
            }),
        ));
        lines.push(rule("    base", Span::raw(or_none(worktree.base.clone()))));
        lines.push(rule(
            "    copy",
            Span::raw(if worktree.copy.is_empty() {
                "none".to_string()
            } else {
                clip(&worktree.copy.join(", "), room)
            }),
        ));
        if let Some(setup) = &worktree.setup {
            let allowed = trust.unwrap_or(false);
            let (note, color) = if allowed {
                ("allowed", GREEN)
            } else {
                ("not allowed: run `arc trust`", RED)
            };
            lines.push(rule(
                "    setup",
                Span::raw(clip(setup, room.saturating_sub(34))),
            ));
            lines.push(rule(
                "    trust",
                Span::styled(note, Style::new().fg(color)),
            ));
        }
    }
    lines
}

fn worktrees_screen(frame: &mut Frame, area: Rect, app: &App) {
    let block = pane(heading(&["Worktrees"]), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let entries = match &app.worktrees {
        Ok(entries) => entries,
        Err(why) => {
            message(
                frame,
                inner,
                vec![
                    Line::styled("  Not in a git repository.", Style::new().fg(AMBER)),
                    Line::styled(format!("  {why}"), dim()),
                ],
            );
            return;
        }
    };
    if entries.is_empty() {
        message(
            frame,
            inner,
            vec![
                Line::styled("  No worktrees from `arc --worktree` here.", dim()),
                Line::default(),
                Line::styled("  arc claude --worktree        start in a new one", dim()),
                Line::styled("  arc omp --worktree=name      name it", dim()),
            ],
        );
        return;
    }
    let mut lines = vec![
        Line::styled(
            "  Each is a branch of this repository with its own folder, under .arc/worktrees.",
            dim(),
        ),
        Line::default(),
    ];
    for (i, entry) in entries.iter().enumerate() {
        let (state, color) = match (entry.dirty, entry.ahead) {
            (true, _) => ("uncommitted changes".to_string(), AMBER),
            (false, 0) => ("clean".to_string(), FAINT),
            (false, n) => (format!("{n} commit(s)"), GREEN),
        };
        lines.push(row_line(
            i == app.index,
            vec![
                Span::raw(format!("{:<20}", clip(&entry.name, 19))),
                Span::styled(format!("{:<22}", clip(&entry.branch, 21)), dim()),
                Span::styled(format!("{state:<22}"), Style::new().fg(color)),
            ],
        ));
    }
    if let Some(entry) = entries.get(app.index) {
        lines.push(Line::default());
        lines.push(rule(
            "  Path",
            Span::raw(clip(
                &entry.dir.display().to_string(),
                (inner.width as usize).saturating_sub(20),
            )),
        ));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn footer(frame: &mut Frame, area: Rect, app: &App, settings: &Settings) {
    let hint = |key: &'static str, label: &'static str| {
        [
            Span::styled(
                format!(" {key} "),
                Style::new().bg(Color::Indexed(237)).fg(Color::White),
            ),
            Span::styled(format!(" {label}  "), dim()),
        ]
    };
    let line = if let Some(confirm) = &app.confirm {
        Line::from(vec![
            Span::styled(format!(" {} ", confirm.text), Style::new().fg(AMBER)),
            Span::styled("y yes · any other key cancels", dim()),
        ])
    } else if let Some((text, _)) = &app.toast {
        Line::styled(format!(" {text}"), Style::new().fg(GREEN))
    } else if app.filters.is_some() || app.detail.is_some() {
        Line::default()
    } else if app.alias.is_some() {
        let mut spans: Vec<Span> = vec![];
        for (k, l) in [("enter", "save"), ("esc", "cancel")] {
            spans.extend(hint(k, l));
        }
        Line::from(spans)
    } else if app.provider.is_some()
        || app.rank.is_some()
        || app.switch.is_some()
        || app.sorting.is_some()
    {
        let mut spans: Vec<Span> = vec![];
        for (k, l) in [("↑↓", "move"), ("enter", "choose"), ("esc", "cancel")] {
            spans.extend(hint(k, l));
        }
        Line::from(spans)
    } else {
        let mut spans: Vec<Span> = vec![];
        let own: &[(&'static str, &'static str)] = match app.screen {
            Screen::Home => &[("↑↓", "move"), ("enter", "start")],
            Screen::Models => &[
                ("↑↓", "move"),
                ("enter", "choose ranking"),
                ("a", "alias"),
                ("d", "details"),
                ("v", "group/flat"),
                ("s", "sort"),
                ("f", "filters"),
                ("r", "reload"),
            ],
            Screen::Workspace if signed_in(settings) => &[
                ("←→", "days"),
                ("↑↓", "jobs"),
                ("enter", "open job"),
                ("r", "reload"),
            ],
            Screen::Workspace => &[("enter", "sign in")],
            Screen::Keys if manages(settings) => {
                &[("↑↓", "move"), ("n", "new key"), ("r", "revoke")]
            }
            Screen::Keys => &[("enter", "sign in")],
            Screen::Guardrails if signed_in(settings) => &[("↑↓", "move"), ("r", "reload")],
            Screen::Guardrails => &[("enter", "sign in")],
            Screen::Mcp => &[
                ("↑↓", "move"),
                ("enter", "connect"),
                ("s", "use saved key"),
                ("r", "remove"),
            ],
            Screen::Worktrees => &[
                ("↑↓", "move"),
                ("enter", "start a tool"),
                ("d", "remove"),
                ("p", "prune"),
                ("r", "reload"),
            ],
            Screen::Settings if settings.layer.is_none() => &[
                ("↑↓", "move"),
                ("←→", "change"),
                ("enter", "open"),
                ("del", "reset"),
                ("p", "save to project"),
            ],
            Screen::Settings => &[
                ("↑↓", "move"),
                ("←→", "change"),
                ("enter", "open"),
                ("del", "reset"),
            ],
        };
        for (k, l) in own {
            spans.extend(hint(k, l));
        }
        spans.extend(hint("w", "workspace"));
        spans.extend(hint("/", "search"));
        spans.extend(hint("1-8", "go to"));
        spans.extend(hint("esc", "back"));
        Line::from(spans)
    };
    frame.render_widget(Paragraph::new(line), area);
}

/// The saved workspaces, over the screen, with the active one marked.
fn switch_pick(frame: &mut Frame, screen: Rect, app: &App) {
    let Some(pick) = &app.switch else { return };
    let width = screen.width.min(64);
    let height = (pick.rows.len() as u16 + 5).min(screen.height);
    let area = Rect::new(
        screen.x + (screen.width.saturating_sub(width)) / 2,
        screen.y + 3.min(screen.height.saturating_sub(height)),
        width,
        height,
    );
    frame.render_widget(Clear, area);
    let block = pane(Line::from(" Switch workspace ").style(dim()), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_width = (inner.width as usize).saturating_sub(4);
    let mut lines = vec![];
    for (i, (workspace, shown)) in pick.rows.iter().enumerate() {
        let on = i == pick.index;
        let active = pick.active.as_deref() == Some(workspace.as_str());
        let mut spans = vec![
            Span::styled(if on { "❯ " } else { "  " }, Style::new().fg(GREEN)),
            Span::styled(
                clip(shown, text_width.saturating_sub(10)),
                if active {
                    Style::new().bold()
                } else {
                    Style::new()
                },
            ),
        ];
        if active {
            spans.push(Span::styled("  ● active", Style::new().fg(GREEN)));
        }
        let mut line = Line::from(spans);
        if on {
            line = line.style(selected());
        }
        lines.push(line);
    }
    let on = pick.index == pick.rows.len();
    let mut line = Line::from(vec![
        Span::styled(if on { "❯ " } else { "  " }, Style::new().fg(GREEN)),
        Span::styled("+ Sign in to another workspace", dim()),
    ]);
    if on {
        line = line.style(selected());
    }
    lines.push(line);
    frame.render_widget(Paragraph::new(lines), inner);
}

/// The rankings of one model, over the models list. A row that the model
/// refuses is dim and says why.
/// The orders of the model table, with the current one marked.
fn sort_pick(frame: &mut Frame, screen: Rect, app: &App) {
    let Some(at) = app.sorting else { return };
    let area = popup_area(screen, 60, Sort::ALL.len() as u16 + 4);
    frame.render_widget(Clear, area);
    let block = pane(Line::from(" Sort models by ").style(dim()), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_width = (inner.width as usize).saturating_sub(18);
    let lines: Vec<Line<'static>> = Sort::ALL
        .iter()
        .enumerate()
        .map(|(i, sort)| {
            let mut line = Line::from(vec![
                Span::styled(if i == at { "❯ " } else { "  " }, Style::new().fg(GREEN)),
                Span::styled(format!("{} ", sort.key()), Style::new().fg(brand())),
                Span::raw(format!("{:<9}", sort.label())),
                Span::styled(clip(sort.hint(), text_width), dim()),
                Span::styled(
                    if *sort == app.sort { " ●" } else { "" },
                    Style::new().fg(GREEN),
                ),
            ]);
            if i == at {
                line = line.style(selected());
            }
            line
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

/// The providers that offer one model, cheapest first, over the models list.
fn provider_pick(frame: &mut Frame, screen: Rect, app: &App) {
    let Some(pick) = &app.provider else { return };
    let width = screen.width.min(64);
    let height = (pick.offers.len() as u16 + 5).min(screen.height);
    let area = Rect::new(
        screen.x + (screen.width.saturating_sub(width)) / 2,
        screen.y + 3.min(screen.height.saturating_sub(height)),
        width,
        height,
    );
    frame.render_widget(Clear, area);
    let block = pane(
        Line::from(format!(" Provider for {} ", clip(&pick.id, 34))).style(dim()),
        true,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_width = (inner.width as usize).saturating_sub(26);
    let mut rows: Vec<(String, String)> = vec![(
        "Any provider".to_string(),
        "the exchange picks the offer".to_string(),
    )];
    rows.extend(pick.offers.iter().map(|offer| {
        let price = match offer.output {
            Some(out) => format!("${out:.2}/M out"),
            None => "no price".to_string(),
        };
        (
            format!("{}{}", offer.name, offer.tag()),
            format!("{price}  {}", offer.region),
        )
    }));
    let lines: Vec<Line<'static>> = rows
        .iter()
        .enumerate()
        .map(|(i, (label, text))| {
            let mut line = Line::from(vec![
                Span::styled(
                    if i == pick.index { "❯ " } else { "  " },
                    Style::new().fg(GREEN),
                ),
                Span::raw(format!("{:<24}", clip(label, 23))),
                Span::styled(clip(text, text_width), dim()),
            ]);
            if i == pick.index {
                line = line.style(selected());
            }
            line
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

fn rank_pick(frame: &mut Frame, screen: Rect, app: &App) {
    let Some(pick) = &app.rank else { return };
    let width = screen.width.min(64);
    let height = (RANKS.len() as u16 + 5 + u16::from(app.web_available)).min(screen.height);
    let area = Rect::new(
        screen.x + (screen.width.saturating_sub(width)) / 2,
        screen.y + 3.min(screen.height.saturating_sub(height)),
        width,
        height,
    );
    frame.render_widget(Clear, area);
    let block = pane(
        Line::from(format!(" Rank {} by ", clip(&pick.id, 36))).style(dim()),
        true,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_width = (inner.width as usize).saturating_sub(14);
    let mut rows: Vec<(String, String, bool)> = vec![(
        "Default".to_string(),
        "the ranking that the name sets".to_string(),
        false,
    )];
    rows.extend(
        RANKS
            .iter()
            .map(|rank| match axis::refusal(pick.single, rank.id) {
                Some(why) => (rank.label.to_string(), why.to_string(), true),
                None => (rank.label.to_string(), rank.text.to_string(), false),
            }),
    );
    if app.web_available {
        rows.push((
            "Web".to_string(),
            format!(
                "search the web (Beta, small fee): {}  [w]",
                if pick.web { "on" } else { "off" }
            ),
            false,
        ));
    }
    let mut lines = vec![];
    for (i, (label, text, refused)) in rows.iter().enumerate() {
        let on = i == pick.index;
        let text_style = if *refused {
            Style::new().fg(FAINT)
        } else {
            dim()
        };
        let mut line = Line::from(vec![
            Span::styled(if on { "❯ " } else { "  " }, Style::new().fg(GREEN)),
            Span::styled(
                format!("{label:<10}"),
                if *refused {
                    Style::new().fg(FAINT)
                } else {
                    Style::new()
                },
            ),
            Span::styled(clip(text, text_width), text_style),
        ]);
        if on {
            line = line.style(selected());
        }
        lines.push(line);
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn alias_pick(frame: &mut Frame, screen: Rect, app: &App) {
    let Some(pick) = &app.alias else { return };
    let width = screen.width.min(64);
    let height = 6.min(screen.height);
    let area = Rect::new(
        screen.x + (screen.width.saturating_sub(width)) / 2,
        screen.y + 3.min(screen.height.saturating_sub(height)),
        width,
        height,
    );
    frame.render_widget(Clear, area);
    let block = pane(
        Line::from(format!(" Alias for {} ", clip(&pick.id, 36))).style(dim()),
        true,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let width = inner.width as usize;
    let note = match &pick.error {
        Some(error) => Line::styled(clip(error, width), Style::new().fg(AMBER)),
        None => Line::styled(
            clip(
                "A short name for `arc claude NAME` and `--model NAME`.",
                width,
            ),
            dim(),
        ),
    };
    let lines = vec![
        Line::from(vec![
            Span::styled("› ", Style::new().fg(brand())),
            Span::raw(pick.name.clone()),
            Span::styled("▏", Style::new().fg(brand())),
        ]),
        Line::default(),
        note,
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

fn palette(frame: &mut Frame, screen: Rect, app: &App, settings: &Settings) {
    let Some(state) = &app.palette else { return };
    let matches = app.palette_matches(settings);
    let width = screen.width.min(64);
    let height = (matches.len().max(1) as u16 + 4).min(screen.height);
    let area = Rect::new(
        screen.x + (screen.width.saturating_sub(width)) / 2,
        screen.y + 3.min(screen.height.saturating_sub(height)),
        width,
        height,
    );
    frame.render_widget(Clear, area);
    let block = pane(Line::from(" Search ").style(dim()), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines = vec![
        Line::from(vec![
            Span::styled("› ", Style::new().fg(brand())),
            Span::raw(state.query.clone()),
            Span::styled("▏", Style::new().fg(brand())),
        ]),
        Line::default(),
    ];
    if matches.is_empty() {
        lines.push(Line::styled(
            format!("Nothing matches “{}”.", state.query),
            dim(),
        ));
    }
    let label_width = (inner.width as usize).saturating_sub(12);
    for (i, item) in matches.iter().enumerate() {
        let on = i == state.index;
        let mut line = Line::from(vec![
            Span::styled(if on { "❯ " } else { "  " }, Style::new().fg(GREEN)),
            Span::raw(format!("{:<label_width$}", clip(&item.label, label_width))),
            Span::styled(format!("{:>8}", item.kind), Style::new().fg(FAINT)),
        ]);
        if on {
            line = line.style(selected());
        }
        lines.push(line);
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::menu::tui::app::{Action, App, Screen};
    use crate::menu::tui::data::{Load, ModelRow};
    use crate::models::market::OfferInfo;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn screen(app: &App, settings: &Settings, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| draw(f, app, settings)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn settings() -> Settings {
        Settings::resolve(Config::default(), "c".into(), |_| None)
    }

    fn model(id: &str, kind: &'static str) -> ModelRow {
        ModelRow {
            id: id.into(),
            kind,
            window: 128_000,
            out_price: Some(0.5),
            cache_read: Some(0.05),
            cache_write: None,
            uptime: Some(0.998),
            uptime_days: [Some(1.0), Some(0.99), Some(1.0)],
            score: Some(61.0),
            providers: 3,
            offers: 4,
            maker: Some("OpenAI".into()),
            creator: Some("openai".into()),
            offer_list: vec![
                offer("acme", "acme/gpt-oss-120b", 0.5, false),
                offer("my-bedrock", "byok-bedrock/gpt-oss-120b", 0.9, true),
            ],
            byok: true,
            parent: None,
        }
    }

    fn offer(provider: &str, deployment: &str, out: f64, byok: bool) -> OfferInfo {
        OfferInfo {
            provider: provider.into(),
            name: provider.into(),
            deployment: deployment.into(),
            region: "us".into(),
            input: Some(out / 4.0),
            output: Some(out),
            cache_read: Some(0.05),
            cache_write: None,
            byok,
            fail_closed: byok,
        }
    }

    #[test]
    fn models_show_a_table_and_a_detail_pane_when_there_is_room() {
        let s = settings();
        let mut app = App::new(&s, false);
        let _: Action = app.go(Screen::Models, &s);
        app.models = Load::Ready(vec![
            model("architect.auto", "router"),
            model("gpt-oss-120b", "model"),
        ]);
        let text = screen(&app, &s, 150, 30);
        println!("{text}");
        assert!(text.contains("out $/M"));
        assert!(text.contains("gpt-oss-120b"));
        assert!(text.contains("made by"));
        let narrow = screen(&app, &s, 90, 30);
        assert!(!narrow.contains("made by"));
    }

    #[test]
    fn the_side_pane_lists_providers_with_prices_and_the_popup_lists_every_offer() {
        let s = settings();
        let mut app = App::new(&s, false);
        let _: Action = app.go(Screen::Models, &s);
        app.models = Load::Ready(vec![model("gpt-oss-120b", "model")]);
        let text = screen(&app, &s, 150, 30);
        println!("{text}");
        assert!(text.contains("provider"));
        assert!(text.contains("my-bedrock byok only"));
        app.detail = Some(0);
        let text = screen(&app, &s, 150, 30);
        println!("{text}");
        assert!(text.contains("byok-bedrock/gpt-oss-120b"));
        assert!(text.contains("cache w"));
    }

    #[test]
    fn the_sort_list_draws_every_order_and_marks_the_current_one() {
        let s = settings();
        let mut app = App::new(&s, false);
        let _: Action = app.go(Screen::Models, &s);
        app.models = Load::Ready(vec![model("gpt-oss-120b", "model")]);
        app.sorting = Some(1);
        let text = screen(&app, &s, 120, 30);
        println!("{text}");
        assert!(text.contains("Sort models by"));
        for sort in Sort::ALL {
            assert!(text.contains(sort.hint()), "{}", sort.label());
        }
    }

    #[test]
    fn the_filter_pane_draws_over_the_models() {
        let mut s = settings();
        s.config.model_filter = Some("family=claude".into());
        let mut app = App::new(&s, false);
        let _: Action = app.go(Screen::Models, &s);
        let _ = app.key(
            ratatui::crossterm::event::KeyEvent::new(
                ratatui::crossterm::event::KeyCode::Char('f'),
                ratatui::crossterm::event::KeyModifiers::NONE,
            ),
            &mut s,
        );
        let text = screen(&app, &s, 120, 34);
        println!("{text}");
        assert!(text.contains("Model family"));
        assert!(text.contains("claude"));
        assert!(text.contains("x clear all"));
    }

    #[test]
    fn a_screen_that_needs_a_token_says_why_and_offers_the_sign_in() {
        let s = settings();
        let mut app = App::new(&s, false);
        let _: Action = app.go(Screen::Workspace, &s);
        let text = screen(&app, &s, 100, 24);
        println!("{text}");
        assert!(text.contains("needs a browser sign-in"));
        assert!(text.contains("sign in now"));
    }

    #[test]
    fn the_header_names_the_organization_and_the_switcher_lists_workspaces() {
        let mut s = settings();
        let saved = |t: &str| crate::config::SavedToken {
            token: t.into(),
            scopes: vec![],
            expires_at: None,
        };
        s.config.sign_in("acme-be", saved("lqc_a"));
        s.config.sign_in("tin", saved("lqc_t"));
        s.config.workspace_labels.insert(
            "acme-be".into(),
            crate::config::WorkspaceLabel {
                name: "Backend".into(),
                organization: Some("Acme".into()),
            },
        );
        s.config.workspace_labels.insert(
            "tin".into(),
            crate::config::WorkspaceLabel {
                name: "Tin".into(),
                organization: Some("Personal".into()),
            },
        );
        let mut app = App::new(&s, false);
        let text = screen(&app, &s, 100, 24);
        println!("{text}");
        assert!(text.contains("Personal › Tin"));
        let mut s2 = s.clone();
        app.key(
            ratatui::crossterm::event::KeyEvent::new(
                ratatui::crossterm::event::KeyCode::Char('w'),
                ratatui::crossterm::event::KeyModifiers::NONE,
            ),
            &mut s2,
        );
        let text = screen(&app, &s, 100, 24);
        println!("{text}");
        assert!(text.contains("Acme › Backend"));
        assert!(text.contains("● active"));
        assert!(text.contains("Sign in to another workspace"));
    }

    #[test]
    fn settings_and_the_palette_draw_on_a_small_terminal() {
        let s = settings();
        let mut app = App::new(&s, false);
        let _: Action = app.go(Screen::Settings, &s);
        let text = screen(&app, &s, 80, 24);
        println!("{text}");
        assert!(text.contains("Ranking"));
        for row in ["Primary model", "Subagent model", "Auto mode model"] {
            assert!(text.contains(row), "{row}");
        }
        assert!(
            text.contains("the subagent model"),
            "the unset value is named"
        );
        app.palette = Some(crate::menu::tui::app::Palette {
            query: "set".into(),
            index: 0,
        });
        let text = screen(&app, &s, 80, 24);
        println!("{text}");
        assert!(text.contains("Search"));
    }

    fn with_project(dir: &std::path::Path, file: &str) -> Settings {
        let path = dir.join(".liquid").join("config.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, file).unwrap();
        let mut s = settings();
        s.use_project(path).unwrap();
        s
    }

    #[test]
    fn the_header_and_settings_name_the_config_in_use() {
        let s = settings();
        let mut app = App::new(&s, false);
        let _: Action = app.go(Screen::Settings, &s);
        let text = screen(&app, &s, 100, 40);
        println!("{text}");
        assert!(text.contains("config global"), "{text}");
        assert!(text.contains("global settings") && text.contains("p saves these settings"));

        let dir = tempfile::tempdir().unwrap();
        let file = "rank = \"fastest\"\ntool = \"omp\"\n[worktree]\nenabled = true\nbase = \"main\"\ncopy = [\".env\"]\nsetup = \"npm ci\"\n";
        let s = with_project(dir.path(), file);
        let text = screen(&app, &s, 100, 40);
        println!("{text}");
        assert!(text.contains("config project"), "{text}");
        assert!(text.contains("project over global") && text.contains("Project file"));
        assert!(
            text.contains("[project]"),
            "a setting from the file is marked"
        );
        assert!(text.contains("omp") && text.contains(".env") && text.contains("not allowed"));
    }

    #[test]
    fn the_worktrees_screen_lists_each_worktree_or_says_why_not() {
        use crate::worktree::Entry;
        let s = settings();
        let mut app = App::new(&s, false);
        let _: Action = app.go(Screen::Worktrees, &s);
        app.worktrees = Err("not in a repository".into());
        let text = screen(&app, &s, 100, 24);
        assert!(text.contains("Not in a git repository"), "{text}");
        app.worktrees = Ok(vec![]);
        let text = screen(&app, &s, 100, 24);
        assert!(text.contains("No worktrees"), "{text}");
        let entry = |name: &str, dirty, ahead| Entry {
            name: name.into(),
            dir: format!("/repo/.arc/worktrees/{name}").into(),
            branch: format!("arc/{name}"),
            dirty,
            ahead,
        };
        app.worktrees = Ok(vec![entry("fix-a", true, 0), entry("try-b", false, 2)]);
        let text = screen(&app, &s, 100, 24);
        println!("{text}");
        assert!(text.contains("arc/fix-a") && text.contains("uncommitted changes"));
        assert!(text.contains("2 commit(s)") && text.contains("/repo/.arc/worktrees/fix-a"));
    }

    #[test]
    fn the_alias_field_draws_with_its_model_name_and_its_error() {
        let s = settings();
        let mut app = App::new(&s, false);
        let _: Action = app.go(Screen::Models, &s);
        app.alias = Some(crate::menu::tui::app::AliasPick {
            id: "qwen3.8-max".into(),
            name: "deep".into(),
            error: None,
        });
        let text = screen(&app, &s, 80, 24);
        println!("{text}");
        assert!(text.contains("Alias for qwen3.8-max"));
        assert!(text.contains("deep"));
        app.alias.as_mut().unwrap().error = Some("`opus` is a built-in alias".into());
        assert!(screen(&app, &s, 80, 24).contains("built-in alias"));
    }

    #[test]
    fn the_model_list_marks_the_models_that_the_key_can_buy() {
        let mut s = settings();
        s.config.cli_token = Some("lqc_t".into());
        let mut app = App::new(&s, false);
        let _: Action = app.go(Screen::Models, &s);
        app.models = Load::Ready(vec![
            model("gpt-6", "model"),
            model("glm-5", "model"),
            model("architect.auto", "router"),
        ]);
        let list: crate::api::GuardrailList = serde_json::from_value(serde_json::json!({
            "guardrails": [{"id": "g", "name": "d", "all_keys": true,
                            "rules": {"excluded_models": ["gpt-*"]}}],
        }))
        .unwrap();
        app.guardrails = Load::Ready(Box::new(super::super::eligibility::KeyGuardrails::new(
            list, None,
        )));
        app.index = 2;
        let text = screen(&app, &s, 130, 24);
        println!("{text}");
        let line = |name: &str| text.lines().position(|l| l.contains(name)).unwrap();
        assert!(line("✓ ") < line("✗ "), "eligible models come first");
        assert!(text.contains("2 eligible first"));
        assert!(text.contains("not eligible: excluded"));
    }

    #[test]
    fn the_guardrails_screen_shows_which_guardrails_cover_the_key() {
        let mut s = settings();
        s.config.cli_token = Some("lqc_t".into());
        s.api_key = Some("lq-live-k1-secret".into());
        let mut app = App::new(&s, false);
        let _ = app.go(Screen::Guardrails, &s);
        let list: crate::api::GuardrailList = serde_json::from_value(serde_json::json!({
            "guardrails": [
                {"id": "g1", "name": "Default", "all_keys": true, "is_default": true,
                 "rules": {"excluded_models": ["gpt-*"]}},
                {"id": "g2", "name": "Interns", "rules": {}},
            ],
            "key_assignments": [{"key_id": "k1", "guardrail_id": "g2"}],
        }))
        .unwrap();
        app.guardrails = Load::Ready(Box::new(super::super::eligibility::KeyGuardrails::new(
            list,
            s.api_key.as_deref(),
        )));
        let text = screen(&app, &s, 100, 24);
        println!("{text}");
        assert!(text.contains("Default"));
        assert!(text.contains("all keys"));
        assert!(text.contains("this key"));
        assert!(text.contains("excluded models"));
        assert!(text.contains("gpt-*"));
    }

    #[test]
    fn a_small_window_shows_a_notice_and_the_minimum_shows_the_menu() {
        let s = settings();
        let mut app = App::new(&s, false);
        for (width, height) in [(1, 1), (10, 3), (MIN_WIDTH - 1, 40), (120, MIN_HEIGHT - 1)] {
            let text = screen(&app, &s, width, height);
            assert!(!text.contains("Settings"), "{width}×{height}\n{text}");
        }
        let text = screen(&app, &s, MIN_WIDTH - 1, MIN_HEIGHT);
        println!("{text}");
        assert!(text.contains("Window too small"));
        assert!(text.contains(&format!("have {}×{MIN_HEIGHT}", MIN_WIDTH - 1)));
        for target in Screen::ALL {
            let _: Action = app.go(target, &s);
            let text = screen(&app, &s, MIN_WIDTH, MIN_HEIGHT);
            assert!(!text.contains("Window too small"), "{text}");
            assert!(text.contains("8 Settings"), "{text}");
        }
        let _: Action = app.go(Screen::Settings, &s);
        let text = screen(&app, &s, MIN_WIDTH, MIN_HEIGHT);
        println!("{text}");
        assert!(text.contains("from the exchange"));
        assert!(text.contains("It saves as you go"));
    }
}
