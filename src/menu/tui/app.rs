//! The state of the full-screen interface and what each key does. Nothing
//! here draws or waits, so the keys can be tested without a terminal.

use super::data::{self, Load, ModelRow, Msg, OfferFilter, Want};
use super::eligibility::KeyGuardrails;
use super::filters::{FilterPane, Outcome};
use crate::api::{Balance, JobSummary, Key, Scope, Usage};
use crate::commands::mcp::Client;
use crate::config::{ModelSlot, Settings, Share};
use crate::harness::Tool;
use crate::models::Facets;
use crate::models::axis::{self, RANKS};
use crate::models::market::OfferInfo;
use crate::options;
use crate::session;
use crate::ui::usd;
use crate::worktree::{Entry, Repo};
use anyhow::{Result, bail};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Models,
    Workspace,
    Keys,
    Guardrails,
    Mcp,
    Worktrees,
    Settings,
}

impl Screen {
    pub const ALL: [Screen; 8] = [
        Screen::Home,
        Screen::Models,
        Screen::Workspace,
        Screen::Keys,
        Screen::Guardrails,
        Screen::Mcp,
        Screen::Worktrees,
        Screen::Settings,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Models => "Models",
            Self::Workspace => "Workspace",
            Self::Keys => "API keys",
            Self::Guardrails => "Guardrails",
            Self::Mcp => "MCP",
            Self::Worktrees => "Worktrees",
            Self::Settings => "Settings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Score,
    Price,
    Window,
    Name,
    Offers,
    Uptime,
}

impl Sort {
    /// The rows of the sort list, in order.
    pub const ALL: [Sort; 6] = [
        Sort::Score,
        Sort::Price,
        Sort::Window,
        Sort::Name,
        Sort::Offers,
        Sort::Uptime,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Score => "score",
            Self::Price => "price",
            Self::Window => "context",
            Self::Name => "name",
            Self::Offers => "offers",
            Self::Uptime => "uptime",
        }
    }

    /// What the order is, for the sort list.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Score => "intelligence score, highest first",
            Self::Price => "output price, cheapest first",
            Self::Window => "context window, largest first",
            Self::Name => "name, A to Z",
            Self::Offers => "offers on the book, most first",
            Self::Uptime => "uptime over three days, highest first",
        }
    }

    /// The key that picks this row in the sort list.
    pub fn key(self) -> char {
        match self {
            Self::Score => 's',
            Self::Price => 'p',
            Self::Window => 'c',
            Self::Name => 'n',
            Self::Offers => 'o',
            Self::Uptime => 'u',
        }
    }
}

/// How the model list reads: one row for each model, or one for each offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Grouped,
    Flat,
}

impl View {
    pub fn label(self) -> &'static str {
        match self {
            Self::Grouped => "grouped",
            Self::Flat => "flat",
        }
    }
}

/// What the loop does for the screen after a key. The screen cannot do these
/// itself: they leave the full screen, or wait on the network.
#[derive(Debug, PartialEq)]
pub enum Action {
    None,
    Quit,
    Launch(&'static str),
    Install(&'static str),
    Resume,
    SignIn {
        keys: bool,
    },
    SaveKey,
    /// Make this workspace the active one.
    Switch(String),
    /// Count the models that pass a filter, then tell the pane.
    CountFilter(Option<String>),
    NewKey,
    ShowJob(String),
    Revoke(String),
    McpSetup {
        client: Client,
        stdio: bool,
    },
    McpRemove(Client),
    /// Start a tool in the worktree of that name.
    LaunchIn {
        tool: &'static str,
        worktree: String,
    },
    WorktreeRemove(String),
    WorktreePrune,
    /// Save the settings to `.arc/config.toml` in this folder.
    InitProject,
    Load(Vec<Want>),
}

/// A question that waits for a yes. Any other key drops it.
pub struct Confirm {
    pub text: String,
    pub on_yes: Action,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Jump {
    Go(Screen),
    Launch(&'static str),
    Install(&'static str),
    SetModel(String),
    SignIn,
    SaveKey,
    Quit,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub label: String,
    pub kind: &'static str,
    pub jump: Jump,
}

/// The list of rankings that opens after Enter on a model. Row 0 keeps the
/// ranking that the name sets, and the rows after it are [`RANKS`].
pub struct RankPick {
    pub id: String,
    /// One model, not a router model or a preset. It refuses some rankings.
    pub single: bool,
    pub index: usize,
    /// Whether the name also carries the web word (Beta). The last row of the
    /// list, or `w`, turns it on and off.
    pub web: bool,
}

/// The list of providers that opens after Enter on a model that more than one
/// provider offers. Row 0 leaves the choice to the exchange, and the rows after
/// it are the offers, cheapest first. The ranking list follows.
pub struct ProviderPick {
    pub id: String,
    pub single: bool,
    pub offers: Vec<OfferInfo>,
    pub index: usize,
}

/// The name field that opens with `a` on a model. Enter saves the name as an
/// alias of the model.
pub struct AliasPick {
    pub id: String,
    pub name: String,
    /// Why the last Enter did not save.
    pub error: Option<String>,
}

/// The list of saved workspaces that opens with `w`. The last row adds one.
pub struct SwitchPick {
    /// The handle of each workspace, and how it shows.
    pub rows: Vec<(String, String)>,
    pub active: Option<String>,
    pub index: usize,
}

pub struct Palette {
    pub query: String,
    pub index: usize,
}

/// One agent on the MCP screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McpRow {
    pub client: Client,
    pub installed: bool,
    pub added: bool,
}

pub enum HomeRow {
    Resume(&'static Tool, String),
    Tool(&'static Tool, bool),
}

/// One setting of the Settings screen.
pub struct Setting {
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    /// The values `←` and `→` step through. The first removes the setting.
    /// An empty list means Enter opens a picker.
    pub choices: &'static [&'static str],
}

pub const SETTINGS: &[Setting] = &[
    Setting {
        key: "model",
        label: "Primary model",
        hint: "Enter picks from the list",
        choices: &[],
    },
    Setting {
        key: "subagent-model",
        label: "Subagent model",
        hint: "Claude Code and OpenCode; Delete resets",
        choices: &[],
    },
    Setting {
        key: "auto-mode-model",
        label: "Auto mode model",
        hint: "Claude Code auto mode; must pass guardrails",
        choices: &[],
    },
    Setting {
        key: "rank",
        label: "Ranking",
        hint: "how a router model weighs offers",
        choices: &[
            "default", "premium", "balanced", "economy", "smartest", "fastest", "cheapest",
        ],
    },
    Setting {
        key: "effort",
        label: "Reasoning effort",
        hint: "how hard the model thinks",
        choices: &["default", "low", "medium", "high"],
    },
    Setting {
        key: "cap",
        label: "Request cap",
        hint: "the most one request may cost, in USD",
        choices: &["none", "0.10", "0.25", "0.50", "1", "2", "5"],
    },
    Setting {
        key: "ttft",
        label: "First-token limit",
        hint: "the slowest first token, in ms",
        choices: &["none", "500", "1000", "2000", "5000"],
    },
    Setting {
        key: "context",
        label: "Context window",
        hint: "what tools are told",
        choices: &["auto", "128k", "200k", "500k", "1m"],
    },
    Setting {
        key: "filter",
        label: "Model filter",
        hint: "Enter chooses filters one at a time",
        choices: &[],
    },
    Setting {
        key: "ui",
        label: "Menu",
        hint: "how `arc` opens",
        choices: &["auto", "tui", "classic"],
    },
    Setting {
        key: "claude-share",
        label: "Claude Code share",
        hint: "what arc claude shares with a plain claude",
        choices: &[
            "none",
            "instructions",
            "instructions,plugins",
            "instructions,plugins,settings",
        ],
    },
];

/// `text` with a capital first letter and a full stop, for a toast.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// The value of a setting, as the screen shows it.
pub fn setting_value(settings: &Settings, key: &str) -> String {
    options::display(settings, key)
}

/// Which choice of the setting is the saved value, if any.
fn current_choice(settings: &Settings, setting: &Setting) -> Option<usize> {
    let config = &settings.config;
    setting.choices.iter().position(|choice| match setting.key {
        "rank" => config.rank.as_deref().unwrap_or("default") == *choice,
        "effort" => config.effort.as_deref().unwrap_or("default") == *choice,
        "ui" => config.ui.as_deref().unwrap_or("auto") == *choice,
        "claude-share" => config
            .claude_share
            .as_deref()
            .is_some_and(|shares| Share::list(shares) == *choice),
        "cap" => match (config.cap_usd, choice.parse::<f64>()) {
            (None, _) => *choice == "none",
            (Some(cap), Ok(value)) => (cap - value).abs() < 1e-9,
            _ => false,
        },
        "ttft" => match (config.ttft_ms, choice.parse::<u32>()) {
            (None, _) => *choice == "none",
            (Some(ms), Ok(value)) => ms == value,
            _ => false,
        },
        "context" => match (config.context_tokens, options::parse_tokens(choice)) {
            (None, _) => *choice == "auto",
            (Some(tokens), Ok(value)) => tokens == value,
            _ => false,
        },
        _ => false,
    })
}

/// Steps a setting to its next or previous choice, in memory. The caller saves.
pub fn cycle_setting(settings: &mut Settings, setting: &Setting, forward: bool) -> Result<String> {
    let len = setting.choices.len();
    if len == 0 {
        bail!("{} has no values to step through", setting.label);
    }
    let next = match (current_choice(settings, setting), forward) {
        (Some(i), true) => (i + 1) % len,
        (Some(i), false) => (i + len - 1) % len,
        (None, true) => 0,
        (None, false) => len - 1,
    };
    let choice = setting.choices[next];
    if setting.key == "cap" {
        settings.config.cap_usd = match choice {
            "none" => None,
            value => Some(value.parse()?),
        };
        return Ok(match settings.config.cap_usd {
            Some(cap) => format!("each request may cost at most {}", usd(cap)),
            None => "no cap (Auto still gets $1.00)".to_string(),
        });
    }
    options::set(settings, setting.key, choice)
}

pub struct App {
    pub screen: Screen,
    pub index: usize,
    pub sort: Sort,
    /// The open list of orders, with the row under the cursor.
    pub sorting: Option<usize>,
    pub view: View,
    /// The offer rows of the flat view, made when the models arrive.
    flat: Vec<ModelRow>,
    /// The scroll of the open details popup of the model under the cursor.
    pub detail: Option<usize>,
    pub filters: Option<FilterPane>,
    pub facets: Facets,
    /// The filter that the table follows: the one in the open pane, else the
    /// saved one.
    pub effective: Option<String>,
    /// The names that the exchange lists for each filter that was asked.
    allowed: std::collections::HashMap<Option<String>, std::collections::HashSet<String>>,
    pub days: u32,
    pub palette: Option<Palette>,
    pub provider: Option<ProviderPick>,
    pub rank: Option<RankPick>,
    pub alias: Option<AliasPick>,
    pub switch: Option<SwitchPick>,
    /// Whether the exchange runs web search. The list of rankings shows the Web
    /// row only when it does.
    pub web_available: bool,
    pub confirm: Option<Confirm>,
    pub toast: Option<(String, Instant)>,
    /// The frame of the banner wave. It stops at the last frame.
    pub step: u32,
    pub tools: Vec<(&'static Tool, bool)>,
    pub resume: Option<(&'static Tool, String)>,
    pub models: Load<Vec<ModelRow>>,
    pub balance: Load<Balance>,
    pub usage: Load<Usage>,
    pub jobs: Load<Vec<JobSummary>>,
    pub keys: Load<Vec<Key>>,
    pub guardrails: Load<Box<KeyGuardrails>>,
    pub mcp: Vec<McpRow>,
    /// Whether the project file may do what it asks. Read when the Settings
    /// screen opens, because it reads and hashes the file.
    pub trust: Option<bool>,
    /// The worktrees that `--worktree` made, or why there are none to list.
    pub worktrees: Result<Vec<Entry>, String>,
    /// The saved model that a pick on the Models screen replaces. A row of
    /// the Settings screen sets it, and every other way in resets it.
    pub pick_for: ModelSlot,
}

/// Reads the worktrees of the repository of the current folder.
pub fn read_worktrees() -> Result<Vec<Entry>, String> {
    Repo::current()
        .and_then(|repo| repo.entries())
        .map_err(|e| format!("{e:#}"))
}

/// Reads the settings of each agent again, to see which have the server.
pub fn read_mcp() -> Vec<McpRow> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    Client::ALL
        .iter()
        .map(|&client| McpRow {
            client,
            installed: home.as_deref().is_some_and(|h| client.installed(h)),
            added: home.as_deref().is_some_and(|h| client.is_added(h)),
        })
        .collect()
}

pub fn signed_in(settings: &Settings) -> bool {
    settings.config.cli_token.is_some()
}

pub fn manages(settings: &Settings) -> bool {
    signed_in(settings) && settings.config.cli_scopes.contains(&Scope::Keys)
}

impl App {
    pub fn new(settings: &Settings, animate: bool) -> Self {
        Self {
            screen: Screen::Home,
            index: 0,
            sort: Sort::Score,
            sorting: None,
            view: View::Grouped,
            flat: vec![],
            detail: None,
            filters: None,
            facets: Facets::default(),
            effective: settings.config.model_filter.clone(),
            allowed: Default::default(),
            days: 7,
            palette: None,
            provider: None,
            rank: None,
            alias: None,
            switch: None,
            web_available: false,
            confirm: None,
            toast: None,
            step: if animate {
                0
            } else {
                crate::menu::banner::FRAMES
            },
            tools: session::startable(),
            resume: session::resume_candidate(settings),
            models: Load::Idle,
            balance: Load::Idle,
            usage: Load::Idle,
            jobs: Load::Idle,
            keys: Load::Idle,
            guardrails: Load::Idle,
            mcp: read_mcp(),
            trust: None,
            worktrees: Ok(vec![]),
            pick_for: ModelSlot::Primary,
        }
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    pub fn tick(&mut self) {
        if self.step < crate::menu::banner::FRAMES {
            self.step += 1;
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(4))
        {
            self.toast = None;
        }
    }

    /// Reads the saved session and the installed tools again, after a tool ran.
    pub fn refresh_sessions(&mut self, settings: &Settings) {
        self.tools = session::startable();
        self.resume = session::resume_candidate(settings);
        self.balance = Load::Idle;
        self.jobs = Load::Idle;
        self.mcp = read_mcp();
    }

    pub fn home_rows(&self) -> Vec<HomeRow> {
        let mut rows = vec![];
        if let Some((tool, hint)) = &self.resume {
            rows.push(HomeRow::Resume(tool, hint.clone()));
        }
        rows.extend(self.tools.iter().map(|(t, ok)| HomeRow::Tool(t, *ok)));
        rows
    }

    /// The models in the order the person chose. Router models stay first.
    pub fn sorted_models(&self) -> Vec<&ModelRow> {
        let Some(models) = self.models.ready() else {
            return vec![];
        };
        let models = match self.view {
            View::Grouped => models,
            View::Flat => &self.flat,
        };
        let mut rows: Vec<&ModelRow> = models.iter().collect();
        if let Some((listed, offers)) = self.effective.as_ref().and_then(|query| {
            Some((
                self.allowed.get(&Some(query.clone()))?,
                OfferFilter::from_query(query),
            ))
        }) {
            rows.retain(|row| row.passes(listed, &offers));
        }
        let nulls_last = |a: Option<f64>, b: Option<f64>, descending: bool| match (a, b) {
            (Some(a), Some(b)) => {
                let order = a.total_cmp(&b);
                if descending { order.reverse() } else { order }
            }
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        };
        let guards = self.guardrails.ready();
        let refused = |row: &ModelRow| guards.is_some_and(|g| g.refusal(row).is_some());
        rows.sort_by(|a, b| {
            refused(a)
                .cmp(&refused(b))
                .then_with(|| (a.kind != "router").cmp(&(b.kind != "router")))
                .then_with(|| match self.sort {
                    Sort::Score => nulls_last(a.score, b.score, true),
                    Sort::Price => nulls_last(a.out_price, b.out_price, false),
                    Sort::Window => b.window.cmp(&a.window),
                    Sort::Name => a.id.cmp(&b.id),
                    Sort::Offers => b.offers.cmp(&a.offers),
                    Sort::Uptime => nulls_last(a.uptime, b.uptime, true),
                })
                .then_with(|| a.id.cmp(&b.id))
        });
        rows
    }

    fn count(&self, settings: &Settings) -> usize {
        match self.screen {
            Screen::Home => self.home_rows().len(),
            Screen::Models => self.sorted_models().len(),
            Screen::Workspace => self.jobs.ready().map_or(0, Vec::len),
            Screen::Keys => self
                .keys
                .ready()
                .map_or(0, |k| k.iter().filter(|k| k.revoked_at.is_none()).count()),
            Screen::Guardrails => self.guardrails.ready().map_or(0, |g| {
                g.list.guardrails.len() + usize::from(g.list.inherited.is_some())
            }),
            Screen::Mcp => self.mcp.len(),
            Screen::Worktrees => self.worktrees.as_ref().map_or(0, Vec::len),
            Screen::Settings => {
                let _ = settings;
                SETTINGS.len()
            }
        }
    }

    /// Opens a screen, and says what it still needs to load.
    pub fn go(&mut self, screen: Screen, settings: &Settings) -> Action {
        self.screen = screen;
        self.index = 0;
        self.pick_for = ModelSlot::Primary;
        self.confirm = None;
        self.provider = None;
        self.rank = None;
        self.switch = None;
        let mut want = vec![];
        match screen {
            Screen::Models => {
                if self.models.is_idle() {
                    want.push(Want::Models);
                }
                if self.guardrails.is_idle() && signed_in(settings) {
                    want.push(Want::Guardrails);
                }
            }
            Screen::Guardrails if signed_in(settings) && self.guardrails.is_idle() => {
                want.push(Want::Guardrails);
            }
            Screen::Workspace if signed_in(settings) => {
                if self.balance.is_idle() {
                    want.push(Want::Balance);
                }
                if self.usage.is_idle() {
                    want.push(Want::Usage(self.days));
                }
                if self.jobs.is_idle() && settings.api_key.is_some() {
                    want.push(Want::Jobs);
                }
            }
            Screen::Keys if manages(settings) && self.keys.is_idle() => {
                want.push(Want::Keys);
            }
            Screen::Mcp => self.mcp = read_mcp(),
            Screen::Worktrees => self.worktrees = read_worktrees(),
            Screen::Settings => self.refresh_trust(settings),
            _ => {}
        }
        for w in &want {
            match w {
                Want::Models => self.models = Load::Loading,
                Want::Balance => self.balance = Load::Loading,
                Want::Usage(_) => self.usage = Load::Loading,
                Want::Jobs => self.jobs = Load::Loading,
                Want::Keys => self.keys = Load::Loading,
                Want::Guardrails => self.guardrails = Load::Loading,
                Want::Facets => {}
            }
        }
        if want.is_empty() {
            Action::None
        } else {
            Action::Load(want)
        }
    }

    /// Everything that depends on the token, so the next screen loads it again.
    /// The model list holds the deployments of the workspace's own clouds, so it
    /// goes too: another workspace must never see or pick them.
    pub fn forget_account(&mut self) {
        self.models = Load::Idle;
        self.allowed.clear();
        self.flat.clear();
        self.facets = Facets::default();
        self.filters = None;
        self.detail = None;
        self.provider = None;
        self.rank = None;
        self.balance = Load::Idle;
        self.usage = Load::Idle;
        self.keys = Load::Idle;
        self.jobs = Load::Idle;
        self.guardrails = Load::Idle;
    }

    pub fn apply(&mut self, msg: Msg) -> Action {
        match msg {
            Msg::Models(r) => {
                self.models.set(r);
                self.flat = self
                    .models
                    .ready()
                    .map(|rows| data::flat(rows))
                    .unwrap_or_default();
                self.detail = None;
                if let Some(query) = &self.effective
                    && !self.allowed.contains_key(&Some(query.clone()))
                {
                    return Action::CountFilter(self.effective.clone());
                }
            }
            Msg::Facets(facets) => {
                self.facets = *facets;
                if let Some(pane) = &self.filters {
                    return Action::CountFilter(pane.query());
                }
            }
            Msg::FilterCount(query, listed) => {
                let note = match &listed {
                    Ok(names) => match names.len() {
                        0 => "No model passes these filters.".to_string(),
                        1 => "1 model passes.".to_string(),
                        n => format!("{n} models pass."),
                    },
                    Err(e) => format!("Could not read the models: {e}"),
                };
                if let Ok(names) = listed {
                    let followed = self.effective == query;
                    self.allowed
                        .insert(query.clone(), names.into_iter().collect());
                    if followed {
                        self.index = 0;
                    }
                }
                if let Some(pane) = self.filters.as_mut().filter(|p| p.query() == query) {
                    pane.note = Some(note);
                }
            }
            Msg::WebSearch(available) => self.web_available = available,
            Msg::Balance(r) => self.balance.set(r),
            Msg::Usage(r) => self.usage.set(r),
            Msg::Jobs(r) => self.jobs.set(r),
            Msg::Guardrails(r) => self.guardrails.set(r),
            Msg::Keys(r) => {
                self.keys.set(r);
                self.index = self.index.min(self.count_keys().saturating_sub(1));
            }
            Msg::Revoked(Ok(id)) => {
                self.say(format!("Revoked {id}."));
                self.keys = Load::Loading;
                return Action::Load(vec![Want::Keys]);
            }
            Msg::Revoked(Err(e)) => self.say(format!("Could not revoke: {e}")),
        }
        Action::None
    }

    fn count_keys(&self) -> usize {
        self.keys
            .ready()
            .map_or(0, |k| k.iter().filter(|k| k.revoked_at.is_none()).count())
    }

    pub fn active_keys(&self) -> Vec<&Key> {
        self.keys
            .ready()
            .map(|keys| keys.iter().filter(|k| k.revoked_at.is_none()).collect())
            .unwrap_or_default()
    }

    pub fn key(&mut self, key: KeyEvent, settings: &mut Settings) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Action::Quit;
        }
        if let Some(confirm) = self.confirm.take() {
            return match key.code {
                KeyCode::Char('y') => confirm.on_yes,
                _ => Action::None,
            };
        }
        if self.filters.is_some() {
            return self.filters_key(key, settings);
        }
        if self.detail.is_some() {
            return self.detail_key(key);
        }
        if self.sorting.is_some() {
            return self.sort_key(key);
        }
        if self.provider.is_some() {
            return self.provider_key(key, settings);
        }
        if self.rank.is_some() {
            return self.rank_key(key, settings);
        }
        if self.alias.is_some() {
            return self.alias_key(key, settings);
        }
        if self.switch.is_some() {
            return self.switch_key(key);
        }
        if self.palette.is_some() {
            return self.palette_key(key, settings);
        }
        let ctrl_k =
            key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('k');
        if ctrl_k || key.code == KeyCode::Char('/') {
            self.palette = Some(Palette {
                query: String::new(),
                index: 0,
            });
            return Action::None;
        }
        if let KeyCode::Char(c) = key.code
            && let Some(screen) = c
                .to_digit(10)
                .and_then(|digit| Screen::ALL.get((digit as usize).checked_sub(1)?))
        {
            return self.go(*screen, settings);
        }
        match key.code {
            KeyCode::Char('w') => return self.open_switch(settings),
            KeyCode::Tab => return self.go(self.next_screen(1), settings),
            KeyCode::BackTab => return self.go(self.next_screen(Screen::ALL.len() - 1), settings),
            KeyCode::Char('q') if self.screen == Screen::Home => return Action::Quit,
            KeyCode::Esc => {
                return if self.screen == Screen::Home {
                    Action::Quit
                } else {
                    self.go(Screen::Home, settings)
                };
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let n = self.count(settings);
                if n > 0 {
                    self.index = (self.index + 1) % n;
                }
                return Action::None;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                let n = self.count(settings);
                if n > 0 {
                    self.index = (self.index + n - 1) % n;
                }
                return Action::None;
            }
            _ => {}
        }
        match self.screen {
            Screen::Home => self.home_key(key),
            Screen::Models => self.models_key(key, settings),
            Screen::Workspace => self.workspace_key(key, settings),
            Screen::Keys => self.keys_key(key, settings),
            Screen::Guardrails => self.guardrails_key(key, settings),
            Screen::Mcp => self.mcp_key(key),
            Screen::Worktrees => self.worktrees_key(key, settings),
            Screen::Settings => self.settings_key(key, settings),
        }
    }

    fn next_screen(&self, by: usize) -> Screen {
        let at = Screen::ALL
            .iter()
            .position(|s| *s == self.screen)
            .unwrap_or(0);
        Screen::ALL[(at + by) % Screen::ALL.len()]
    }

    fn home_key(&mut self, key: KeyEvent) -> Action {
        if key.code != KeyCode::Enter {
            return Action::None;
        }
        match self.home_rows().get(self.index) {
            Some(HomeRow::Resume(..)) => Action::Resume,
            Some(HomeRow::Tool(tool, true)) => Action::Launch(tool.id),
            Some(HomeRow::Tool(tool, false)) => self.offer_install(tool),
            None => Action::None,
        }
    }

    fn offer_install(&mut self, tool: &'static Tool) -> Action {
        match tool.install() {
            Some(how) => {
                self.confirm = Some(Confirm {
                    text: format!(
                        "{} is not installed. Run `{}`?",
                        tool.name,
                        how.replace('\n', "; ")
                    ),
                    on_yes: Action::Install(tool.id),
                });
            }
            None => self.say(format!(
                "{} is not installed. See its documentation.",
                tool.name
            )),
        }
        Action::None
    }

    fn models_key(&mut self, key: KeyEvent, settings: &mut Settings) -> Action {
        match key.code {
            KeyCode::Char('s') => {
                self.sorting = Sort::ALL.iter().position(|sort| *sort == self.sort);
                return Action::None;
            }
            KeyCode::Char('f') => return self.open_filters(settings),
            KeyCode::Char('a') => {
                if let Some(id) = self.sorted_models().get(self.index).map(|m| m.id.clone()) {
                    self.alias = Some(AliasPick {
                        id,
                        name: String::new(),
                        error: None,
                    });
                }
                return Action::None;
            }
            KeyCode::Char('v') => {
                self.view = match self.view {
                    View::Grouped => View::Flat,
                    View::Flat => View::Grouped,
                };
            }
            KeyCode::Char('d') => {
                if !self.sorted_models().is_empty() {
                    self.detail = Some(0);
                }
                return Action::None;
            }
            KeyCode::Char('r') => {
                self.allowed.clear();
                self.models = Load::Loading;
                let mut want = vec![Want::Models];
                if signed_in(settings) {
                    self.guardrails = Load::Loading;
                    want.push(Want::Guardrails);
                }
                return Action::Load(want);
            }
            KeyCode::Enter => {
                let Some((id, single, offers)) = self
                    .sorted_models()
                    .get(self.index)
                    .map(|m| (m.id.clone(), m.kind == "model", self.choosable_offers(m)))
                else {
                    return Action::None;
                };
                if offers.len() > 1 {
                    let (base, _, _) = axis::split_suffix(self.picked(settings));
                    let index = offers
                        .iter()
                        .position(|offer| offer.deployment == base)
                        .map_or(0, |i| i + 1);
                    self.provider = Some(ProviderPick {
                        id,
                        single,
                        offers,
                        index,
                    });
                } else {
                    self.open_rank(id, single, settings);
                }
                return Action::None;
            }
            _ => return Action::None,
        }
        self.index = 0;
        Action::None
    }

    /// The offers that a person may pick between for a row: those of a model
    /// in the grouped view, with the offers that the filter refuses left out.
    /// Fewer than two providers means there is nothing to pick.
    fn choosable_offers(&self, row: &ModelRow) -> Vec<OfferInfo> {
        if row.kind != "model" || row.parent.is_some() {
            return vec![];
        }
        let filter = self
            .effective
            .as_deref()
            .map(OfferFilter::from_query)
            .unwrap_or_default();
        let offers: Vec<OfferInfo> = row
            .offer_list
            .iter()
            .filter(|offer| filter.admits(offer))
            .cloned()
            .collect();
        let mut providers: Vec<&str> = offers.iter().map(|o| o.provider.as_str()).collect();
        providers.sort_unstable();
        providers.dedup();
        if providers.len() > 1 { offers } else { vec![] }
    }

    /// The saved model that a pick replaces, or an empty text when it is not set.
    pub fn picked<'a>(&self, settings: &'a Settings) -> &'a str {
        settings.model_of(self.pick_for).unwrap_or_default()
    }

    fn open_rank(&mut self, id: String, single: bool, settings: &Settings) {
        let (base, current, _) = axis::split_suffix(self.picked(settings));
        let web = self.web_available && axis::web_default(self.picked(settings), &id);
        let same = base == id || base.replace('.', "/") == id;
        let at = match current {
            Some(ranking) if same => RANKS
                .iter()
                .position(|rank| rank.id == ranking)
                .map_or(0, |i| i + 1),
            _ => 0,
        };
        self.rank = Some(RankPick {
            id,
            single,
            index: at,
            web,
        });
    }

    fn provider_key(&mut self, key: KeyEvent, settings: &Settings) -> Action {
        let Some(pick) = self.provider.as_mut() else {
            return Action::None;
        };
        let rows = pick.offers.len() + 1;
        match key.code {
            KeyCode::Esc => self.provider = None,
            KeyCode::Down | KeyCode::Char('j') => pick.index = (pick.index + 1) % rows,
            KeyCode::Up | KeyCode::Char('k') => pick.index = (pick.index + rows - 1) % rows,
            KeyCode::Enter => {
                let id = match pick.index.checked_sub(1) {
                    None => pick.id.clone(),
                    Some(i) => pick.offers[i].deployment.clone(),
                };
                let single = pick.single;
                self.provider = None;
                self.open_rank(id, single, settings);
            }
            _ => {}
        }
        Action::None
    }

    fn open_filters(&mut self, settings: &Settings) -> Action {
        self.filters = Some(FilterPane::new(settings.config.model_filter.as_deref()));
        self.effective = settings.config.model_filter.clone();
        Action::Load(vec![Want::Facets])
    }

    fn filters_key(&mut self, key: KeyEvent, settings: &mut Settings) -> Action {
        let names: Vec<String> = self
            .models
            .ready()
            .map(|rows| {
                rows.iter()
                    .filter(|row| row.kind == "model")
                    .map(|row| row.id.clone())
                    .collect()
            })
            .unwrap_or_default();
        let Some(pane) = self.filters.as_mut() else {
            return Action::None;
        };
        match pane.key(key, &self.facets, &names) {
            Outcome::None => Action::None,
            Outcome::Close => {
                self.filters = None;
                self.effective = settings.config.model_filter.clone();
                self.index = 0;
                match self.allowed.contains_key(&self.effective) || self.effective.is_none() {
                    true => Action::None,
                    false => Action::CountFilter(self.effective.clone()),
                }
            }
            Outcome::Count(query) => {
                self.effective = query.clone();
                Action::CountFilter(query)
            }
            Outcome::Save(query) => {
                settings.config.model_filter = query.clone();
                match settings.save() {
                    Ok(()) => {
                        pane.saved();
                        self.filters = None;
                        self.effective = query.clone();
                        self.index = 0;
                        self.say(match query {
                            Some(query) => {
                                format!("Coding agents see only models that pass {query}.")
                            }
                            None => "Filter removed. Coding agents see every model.".to_string(),
                        });
                    }
                    Err(e) => self.say(format!("Could not save the filter: {e:#}")),
                }
                Action::None
            }
        }
    }

    fn sort_key(&mut self, key: KeyEvent) -> Action {
        let Some(at) = self.sorting else {
            return Action::None;
        };
        let rows = Sort::ALL.len();
        let chosen = match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.sorting = None;
                return Action::None;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.sorting = Some((at + 1) % rows);
                return Action::None;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.sorting = Some((at + rows - 1) % rows);
                return Action::None;
            }
            KeyCode::Enter => Sort::ALL[at],
            KeyCode::Char(c) => match Sort::ALL.iter().find(|sort| sort.key() == c) {
                Some(sort) => *sort,
                None => return Action::None,
            },
            _ => return Action::None,
        };
        self.sort = chosen;
        self.sorting = None;
        self.index = 0;
        Action::None
    }

    fn detail_key(&mut self, key: KeyEvent) -> Action {
        let Some(scroll) = self.detail.as_mut() else {
            return Action::None;
        };
        match key.code {
            KeyCode::Esc | KeyCode::Char('d' | 'q') | KeyCode::Enter => self.detail = None,
            KeyCode::Down | KeyCode::Char('j') => *scroll += 1,
            KeyCode::Up | KeyCode::Char('k') => *scroll = scroll.saturating_sub(1),
            _ => {}
        }
        Action::None
    }

    fn rank_key(&mut self, key: KeyEvent, settings: &mut Settings) -> Action {
        let Some(pick) = self.rank.as_mut() else {
            return Action::None;
        };
        // Row 0 keeps the name's own ranking, the rows after it are `RANKS`,
        // and the last row, where there is one, turns the web search on and off.
        let rows = RANKS.len() + 1 + usize::from(self.web_available);
        match key.code {
            KeyCode::Char('w') if self.web_available => pick.web = !pick.web,
            KeyCode::Esc => self.rank = None,
            KeyCode::Down | KeyCode::Char('j') => pick.index = (pick.index + 1) % rows,
            KeyCode::Up | KeyCode::Char('k') => pick.index = (pick.index + rows - 1) % rows,
            KeyCode::Enter if self.web_available && pick.index == RANKS.len() + 1 => {
                pick.web = !pick.web;
            }
            KeyCode::Enter => {
                let name = match pick.index.checked_sub(1).map(|i| &RANKS[i]) {
                    None => axis::with_suffix(&pick.id, None, pick.web && self.web_available),
                    Some(rank) => {
                        if let Some(why) = axis::refusal(pick.single, rank.id) {
                            let text = format!("{} is not available here: {why}.", rank.label);
                            self.say(text);
                            return Action::None;
                        }
                        axis::with_suffix(&pick.id, Some(rank.id), pick.web && self.web_available)
                    }
                };
                self.rank = None;
                self.set_model(settings, &name);
            }
            _ => {}
        }
        Action::None
    }

    fn alias_key(&mut self, key: KeyEvent, settings: &mut Settings) -> Action {
        let Some(pick) = self.alias.as_mut() else {
            return Action::None;
        };
        match key.code {
            KeyCode::Esc => self.alias = None,
            KeyCode::Backspace => {
                pick.name.pop();
                pick.error = None;
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                pick.name.push(c);
                pick.error = None;
            }
            KeyCode::Enter => match crate::commands::save_alias(settings, &pick.name, &pick.id) {
                Ok(()) => {
                    let text = format!("Alias {} is now {}.", pick.name, pick.id);
                    self.alias = None;
                    self.say(text);
                }
                Err(e) => pick.error = Some(format!("{e:#}")),
            },
            _ => {}
        }
        Action::None
    }

    /// Opens the list of saved workspaces. With one, there is nothing to
    /// choose, so the toast says how to add another.
    fn open_switch(&mut self, settings: &Settings) -> Action {
        let config = &settings.config;
        let rows: Vec<(String, String)> = config
            .known_workspaces()
            .into_iter()
            .map(|w| {
                let shown = config.workspace_display(&w);
                (w, shown)
            })
            .collect();
        if rows.len() < 2 {
            self.say("One workspace is saved. Pick another one in the web application, then sign in again with enter on Workspace.");
            return Action::None;
        }
        let active = config.active_workspace().map(str::to_string);
        let index = rows
            .iter()
            .position(|(w, _)| Some(w) == active.as_ref())
            .unwrap_or(0);
        self.switch = Some(SwitchPick {
            rows,
            active,
            index,
        });
        Action::None
    }

    fn switch_key(&mut self, key: KeyEvent) -> Action {
        let Some(pick) = self.switch.as_mut() else {
            return Action::None;
        };
        // The last row signs in to one more workspace.
        let rows = pick.rows.len() + 1;
        match key.code {
            KeyCode::Esc | KeyCode::Char('w') | KeyCode::Char('q') => self.switch = None,
            KeyCode::Down | KeyCode::Char('j') => pick.index = (pick.index + 1) % rows,
            KeyCode::Up | KeyCode::Char('k') => pick.index = (pick.index + rows - 1) % rows,
            KeyCode::Enter => {
                let chosen = pick.rows.get(pick.index).map(|(w, _)| w.clone());
                let active = pick.active.clone();
                self.switch = None;
                return match chosen {
                    Some(w) if Some(&w) == active.as_ref() => Action::None,
                    Some(w) => Action::Switch(w),
                    None => Action::SignIn { keys: false },
                };
            }
            _ => {}
        }
        Action::None
    }

    /// Saves `id` as the model that `pick_for` names. A pick for the subagent
    /// or the auto mode model goes back to its row of the Settings screen.
    fn set_model(&mut self, settings: &mut Settings, id: &str) {
        let slot = self.pick_for;
        self.save_slot(settings, slot, id);
        if slot != ModelSlot::Primary {
            self.go(Screen::Settings, settings);
            self.index = SETTINGS
                .iter()
                .position(|s| s.key == slot.key())
                .unwrap_or_default();
        }
    }

    fn save_slot(&mut self, settings: &mut Settings, slot: ModelSlot, value: &str) {
        let saved = crate::commands::set_model(settings, slot, value).and_then(|saved| {
            settings.save()?;
            Ok(saved)
        });
        match saved {
            Ok(saved) => self.say(sentence(&crate::commands::saved_message(
                slot,
                saved.as_deref(),
            ))),
            Err(e) => self.say(format!("Could not save: {e:#}")),
        }
    }

    fn workspace_key(&mut self, key: KeyEvent, settings: &Settings) -> Action {
        if !signed_in(settings) {
            return if key.code == KeyCode::Enter {
                Action::SignIn { keys: false }
            } else {
                Action::None
            };
        }
        match key.code {
            KeyCode::Left | KeyCode::Right => {
                let days = [1, 7, 30];
                let at = days.iter().position(|d| *d == self.days).unwrap_or(1);
                let next = if key.code == KeyCode::Right {
                    at + 1
                } else {
                    at + 2
                };
                self.days = days[next % 3];
                self.usage = Load::Loading;
                Action::Load(vec![Want::Usage(self.days)])
            }
            KeyCode::Char('r') => {
                self.balance = Load::Loading;
                self.usage = Load::Loading;
                Action::Load(vec![Want::Balance, Want::Usage(self.days)])
            }
            KeyCode::Enter => match self.jobs.ready().and_then(|j| j.get(self.index)) {
                Some(job) => Action::ShowJob(job.job_id.clone()),
                None => Action::None,
            },
            _ => Action::None,
        }
    }

    /// The tool that a worktree starts: the one of the last session, else the
    /// saved default, else Claude Code.
    pub fn refresh_trust(&mut self, settings: &Settings) {
        self.trust = crate::trust::status(settings);
    }

    /// Reads the worktree list again and goes back to its first row.
    pub fn reload_worktrees(&mut self) {
        self.worktrees = read_worktrees();
        self.index = 0;
    }

    /// Asks a yes or no question; any other key drops it.
    fn ask(&mut self, text: impl Into<String>, on_yes: Action) -> Action {
        self.confirm = Some(Confirm {
            text: text.into(),
            on_yes,
        });
        Action::None
    }

    fn tool_for_worktree(&self, settings: &Settings) -> &'static str {
        let saved = settings.config.tool.as_deref();
        let id = self.resume.as_ref().map(|(tool, _)| tool.id).or(saved);
        id.and_then(|id| crate::launch::find_tool(id).ok())
            .map_or("claude-code", |tool| tool.id)
    }

    fn worktrees_key(&mut self, key: KeyEvent, settings: &Settings) -> Action {
        match key.code {
            KeyCode::Char('r') => {
                self.worktrees = read_worktrees();
                return Action::None;
            }
            KeyCode::Char('p') => {
                return self.ask(
                    "Remove every worktree with no changes and no commits?",
                    Action::WorktreePrune,
                );
            }
            _ => {}
        }
        let Some(entry) = self
            .worktrees
            .as_ref()
            .ok()
            .and_then(|list| list.get(self.index))
        else {
            return Action::None;
        };
        match key.code {
            KeyCode::Enter => Action::LaunchIn {
                tool: self.tool_for_worktree(settings),
                worktree: entry.name.clone(),
            },
            KeyCode::Char('d') => {
                let text = if entry.dirty {
                    format!("{} has uncommitted changes. Remove it?", entry.name)
                } else {
                    format!("Remove the worktree {}?", entry.name)
                };
                let name = entry.name.clone();
                self.ask(text, Action::WorktreeRemove(name))
            }
            _ => Action::None,
        }
    }

    fn mcp_key(&mut self, key: KeyEvent) -> Action {
        let Some(row) = self.mcp.get(self.index).copied() else {
            return Action::None;
        };
        match key.code {
            KeyCode::Enter => Action::McpSetup {
                client: row.client,
                stdio: false,
            },
            KeyCode::Char('s') => Action::McpSetup {
                client: row.client,
                stdio: true,
            },
            KeyCode::Char('r') if row.added => {
                self.confirm = Some(Confirm {
                    text: format!("Remove arc from {}?", row.client.label()),
                    on_yes: Action::McpRemove(row.client),
                });
                Action::None
            }
            _ => Action::None,
        }
    }

    fn keys_key(&mut self, key: KeyEvent, settings: &Settings) -> Action {
        if !manages(settings) {
            return if key.code == KeyCode::Enter {
                Action::SignIn { keys: true }
            } else {
                Action::None
            };
        }
        match key.code {
            KeyCode::Char('n') => Action::NewKey,
            KeyCode::Char('r') => {
                if let Some(k) = self.active_keys().get(self.index) {
                    self.confirm = Some(Confirm {
                        text: format!("Revoke {} ({})? This cannot be undone.", k.name, k.key_id),
                        on_yes: Action::Revoke(k.key_id.clone()),
                    });
                }
                Action::None
            }
            _ => Action::None,
        }
    }

    fn guardrails_key(&mut self, key: KeyEvent, settings: &Settings) -> Action {
        if !signed_in(settings) {
            return if key.code == KeyCode::Enter {
                Action::SignIn { keys: false }
            } else {
                Action::None
            };
        }
        if key.code == KeyCode::Char('r') {
            self.guardrails = Load::Loading;
            return Action::Load(vec![Want::Guardrails]);
        }
        Action::None
    }

    fn settings_key(&mut self, key: KeyEvent, settings: &mut Settings) -> Action {
        let Some(setting) = SETTINGS.get(self.index) else {
            return Action::None;
        };
        let slot = ModelSlot::from_key(setting.key);
        match key.code {
            KeyCode::Char('p') => {
                if settings.layer.is_some() {
                    self.say("Already using a project file.");
                    Action::None
                } else {
                    self.ask(
                        "Save these settings to .arc/config.toml in this folder?",
                        Action::InitProject,
                    )
                }
            }
            KeyCode::Enter if slot.is_some() => {
                let action = self.go(Screen::Models, settings);
                self.pick_for = slot.unwrap_or_default();
                action
            }
            KeyCode::Delete | KeyCode::Backspace
                if slot.is_some_and(|slot| slot != ModelSlot::Primary) =>
            {
                self.save_slot(settings, slot.unwrap_or_default(), "off");
                Action::None
            }
            KeyCode::Enter if setting.key == "filter" => self.open_filters(settings),
            KeyCode::Left | KeyCode::Right | KeyCode::Enter if !setting.choices.is_empty() => {
                let forward = key.code != KeyCode::Left;
                match cycle_setting(settings, setting, forward).and_then(|m| {
                    settings.save()?;
                    Ok(m)
                }) {
                    Ok(message) => self.say(message),
                    Err(e) => self.say(format!("{e:#}")),
                }
                Action::None
            }
            _ => Action::None,
        }
    }

    /// Everything the palette can open, in the order it lists them.
    pub fn palette_items(&self, settings: &Settings) -> Vec<Item> {
        let mut items: Vec<Item> = Screen::ALL
            .iter()
            .map(|s| Item {
                label: s.title().to_string(),
                kind: "go to",
                jump: Jump::Go(*s),
            })
            .collect();
        items.extend(self.tools.iter().map(|(t, ok)| {
            if *ok {
                Item {
                    label: format!("Start {}", t.name),
                    kind: "agent",
                    jump: Jump::Launch(t.id),
                }
            } else {
                Item {
                    label: format!("Install {}", t.name),
                    kind: "agent",
                    jump: Jump::Install(t.id),
                }
            }
        }));
        if let Some(models) = self.models.ready() {
            items.extend(models.iter().map(|m| Item {
                label: format!("Use {}", m.id),
                kind: "model",
                jump: Jump::SetModel(m.id.clone()),
            }));
        }
        for setting in SETTINGS {
            items.push(Item {
                label: format!(
                    "{}: {}",
                    setting.label,
                    setting_value(settings, setting.key)
                ),
                kind: "setting",
                jump: Jump::Go(Screen::Settings),
            });
        }
        items.push(Item {
            label: "Sign in with the browser".to_string(),
            kind: "account",
            jump: Jump::SignIn,
        });
        items.push(Item {
            label: "Save an API key".to_string(),
            kind: "account",
            jump: Jump::SaveKey,
        });
        items.push(Item {
            label: "Quit".to_string(),
            kind: "liquid",
            jump: Jump::Quit,
        });
        items
    }

    /// The palette's matches for its query, best first.
    pub fn palette_matches(&self, settings: &Settings) -> Vec<Item> {
        let Some(palette) = &self.palette else {
            return vec![];
        };
        let items = self.palette_items(settings);
        if palette.query.is_empty() {
            return items.into_iter().take(9).collect();
        }
        let mut scored: Vec<(f64, Item)> = items
            .into_iter()
            .filter_map(|item| {
                fuzzy(&palette.query, &format!("{} {}", item.label, item.kind)).map(|s| (s, item))
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.into_iter().take(9).map(|(_, item)| item).collect()
    }

    fn palette_key(&mut self, key: KeyEvent, settings: &mut Settings) -> Action {
        let matches = self.palette_matches(settings);
        let Some(palette) = self.palette.as_mut() else {
            return Action::None;
        };
        match key.code {
            KeyCode::Esc => self.palette = None,
            KeyCode::Down => palette.index = (palette.index + 1) % matches.len().max(1),
            KeyCode::Up => {
                palette.index = (palette.index + matches.len().max(1) - 1) % matches.len().max(1)
            }
            KeyCode::Backspace => {
                palette.query.pop();
                palette.index = 0;
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                palette.query.push(c);
                palette.index = 0;
            }
            KeyCode::Enter => {
                let choice = matches.get(palette.index).cloned();
                self.palette = None;
                if let Some(item) = choice {
                    return self.jump(item.jump, settings);
                }
            }
            _ => {}
        }
        Action::None
    }

    fn jump(&mut self, jump: Jump, settings: &mut Settings) -> Action {
        match jump {
            Jump::Go(screen) => self.go(screen, settings),
            Jump::Launch(id) => Action::Launch(id),
            Jump::Install(id) => match crate::harness::find(id) {
                Some(tool) => self.offer_install(tool),
                None => Action::None,
            },
            Jump::SetModel(id) => {
                self.set_model(settings, &id);
                Action::None
            }
            Jump::SignIn => Action::SignIn { keys: false },
            Jump::SaveKey => Action::SaveKey,
            Jump::Quit => Action::Quit,
        }
    }
}

/// A subsequence match, scored higher for runs of letters and short text.
/// `None` when the letters do not appear in order.
pub fn fuzzy(query: &str, text: &str) -> Option<f64> {
    let text = text.to_lowercase();
    let mut from = 0;
    let mut last: Option<usize> = None;
    let mut score = 0.0;
    for ch in query.to_lowercase().chars().filter(|c| !c.is_whitespace()) {
        let at = from + text[from..].find(ch)?;
        score += if last.is_some_and(|l| at == l + 1) {
            3.0
        } else {
            1.0
        };
        if at == 0 {
            score += 2.0;
        }
        last = Some(at);
        from = at + ch.len_utf8();
    }
    Some(score - text.len() as f64 * 0.01)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use ratatui::crossterm::event::KeyEvent;

    fn settings() -> Settings {
        Settings::resolve(Config::default(), "c".into(), |_| None)
    }

    #[test]
    fn the_worktrees_screen_starts_removes_and_prunes_with_a_confirmation() {
        let mut s = Settings::resolve(crate::config::Config::default(), "c".into(), |_| None);
        let mut app = App::new(&s, false);
        let _ = app.go(Screen::Worktrees, &s);
        app.worktrees = Ok(vec![Entry {
            name: "w".into(),
            dir: "/r/w".into(),
            branch: "arc/w".into(),
            dirty: true,
            ahead: 0,
        }]);
        assert_eq!(
            press(&mut app, &mut s, KeyCode::Enter),
            Action::LaunchIn {
                tool: "claude-code",
                worktree: "w".into()
            }
        );
        assert_eq!(press(&mut app, &mut s, KeyCode::Char('d')), Action::None);
        let confirm = app.confirm.take().unwrap();
        assert!(confirm.text.contains("uncommitted"), "{}", confirm.text);
        assert_eq!(confirm.on_yes, Action::WorktreeRemove("w".into()));
        press(&mut app, &mut s, KeyCode::Char('p'));
        assert_eq!(app.confirm.take().unwrap().on_yes, Action::WorktreePrune);
        s.config.tool = Some("omp".into());
        assert!(matches!(
            press(&mut app, &mut s, KeyCode::Enter),
            Action::LaunchIn { tool: "omp", .. }
        ));
    }

    #[test]
    fn the_settings_screen_offers_a_project_file_only_when_there_is_none() {
        let mut s = Settings::resolve(crate::config::Config::default(), "c".into(), |_| None);
        let mut app = App::new(&s, false);
        let _ = app.go(Screen::Settings, &s);
        press(&mut app, &mut s, KeyCode::Char('p'));
        assert_eq!(app.confirm.take().unwrap().on_yes, Action::InitProject);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".liquid").join("config.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "").unwrap();
        s.use_project(path).unwrap();
        press(&mut app, &mut s, KeyCode::Char('p'));
        assert!(app.confirm.is_none());
    }

    fn press(app: &mut App, settings: &mut Settings, code: KeyCode) -> Action {
        app.key(KeyEvent::new(code, KeyModifiers::NONE), settings)
    }

    fn row(
        id: &str,
        kind: &'static str,
        score: Option<f64>,
        price: Option<f64>,
        window: u64,
    ) -> ModelRow {
        ModelRow {
            id: id.into(),
            kind,
            window,
            out_price: price,
            cache_read: None,
            cache_write: None,
            uptime: None,
            uptime_days: [None; crate::models::market::UPTIME_DAYS],
            score,
            providers: 1,
            offers: 1,
            maker: None,
            creator: None,
            offer_list: vec![],
            byok: false,
            parent: None,
        }
    }

    #[test]
    fn v_flips_between_a_row_for_each_model_and_a_row_for_each_offer() {
        let mut s = settings();
        let mut app = App::new(&s, false);
        let _ = app.go(Screen::Models, &s);
        let mut model = row("m", "model", None, Some(1.0), 8);
        model.offer_list = ["a", "b"]
            .map(|p| crate::models::market::OfferInfo {
                provider: p.into(),
                name: p.into(),
                deployment: format!("{p}/m"),
                region: "us".into(),
                input: None,
                output: Some(1.0),
                cache_read: None,
                cache_write: None,
                byok: p == "b",
                fail_closed: false,
            })
            .to_vec();
        let _ = app.apply(Msg::Models(Ok(vec![
            row("architect.auto", "router", None, None, 8),
            model,
        ])));
        assert_eq!(app.sorted_models().len(), 2);
        press(&mut app, &mut s, KeyCode::Char('v'));
        let ids: Vec<&str> = app.sorted_models().iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["architect.auto", "a/m", "b/m"]);
        press(&mut app, &mut s, KeyCode::Down);
        press(&mut app, &mut s, KeyCode::Down);
        press(&mut app, &mut s, KeyCode::Enter);
        press(&mut app, &mut s, KeyCode::Down);
        press(&mut app, &mut s, KeyCode::Down);
        assert_eq!(app.rank.as_ref().map(|r| r.id.as_str()), Some("b/m"));
    }

    #[test]
    fn enter_on_a_model_with_several_providers_asks_for_one_before_the_ranking() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Settings::resolve(Config::default(), dir.path().join("config.toml"), |_| None);
        let mut app = App::new(&s, false);
        let _ = app.go(Screen::Models, &s);
        let mut model = row("m", "model", None, Some(1.0), 8);
        model.offer_list = ["a", "b"]
            .map(|p| OfferInfo {
                provider: p.into(),
                name: p.into(),
                deployment: format!("{p}/m"),
                region: "us".into(),
                input: None,
                output: Some(1.0),
                cache_read: None,
                cache_write: None,
                byok: false,
                fail_closed: false,
            })
            .to_vec();
        let _ = app.apply(Msg::Models(Ok(vec![model])));
        press(&mut app, &mut s, KeyCode::Enter);
        assert!(app.provider.is_some() && app.rank.is_none());
        press(&mut app, &mut s, KeyCode::Down);
        press(&mut app, &mut s, KeyCode::Down);
        press(&mut app, &mut s, KeyCode::Enter);
        assert!(app.provider.is_none());
        assert_eq!(app.rank.as_ref().map(|r| r.id.as_str()), Some("b/m"));
        press(&mut app, &mut s, KeyCode::Enter);
        assert_eq!(s.model(), "b/m");

        press(&mut app, &mut s, KeyCode::Enter);
        assert_eq!(app.provider.as_ref().map(|p| p.index), Some(2));
        press(&mut app, &mut s, KeyCode::Up);
        press(&mut app, &mut s, KeyCode::Up);
        press(&mut app, &mut s, KeyCode::Enter);
        press(&mut app, &mut s, KeyCode::Enter);
        assert_eq!(s.model(), "m", "Any provider keeps the bare name");
    }

    #[test]
    fn a_model_with_one_provider_goes_straight_to_the_ranking() {
        let mut s = settings();
        let mut app = App::new(&s, false);
        let _ = app.go(Screen::Models, &s);
        let mut model = row("m", "model", None, Some(1.0), 8);
        model.offer_list = ["a", "a"]
            .map(|p| OfferInfo {
                provider: p.into(),
                name: p.into(),
                deployment: format!("{p}/m"),
                region: "us".into(),
                input: None,
                output: Some(1.0),
                cache_read: None,
                cache_write: None,
                byok: false,
                fail_closed: false,
            })
            .to_vec();
        let _ = app.apply(Msg::Models(Ok(vec![model])));
        press(&mut app, &mut s, KeyCode::Enter);
        assert!(app.provider.is_none() && app.rank.is_some());
    }

    #[test]
    fn the_table_follows_the_filter_that_the_pane_sets_and_goes_back_on_esc() {
        let mut s = settings();
        let mut app = App::new(&s, false);
        let _ = app.go(Screen::Models, &s);
        let mut own = row("claude-opus-5-5", "model", None, None, 8);
        own.byok = true;
        own.offer_list = vec![
            crate::models::market::OfferInfo {
                provider: "acme".into(),
                name: "acme".into(),
                deployment: "acme/claude-opus-5-5".into(),
                region: "us".into(),
                input: None,
                output: Some(1.0),
                cache_read: None,
                cache_write: None,
                byok: false,
                fail_closed: false,
            },
            crate::models::market::OfferInfo {
                provider: "byok-anthropic".into(),
                name: "byok-anthropic".into(),
                deployment: "byok-anthropic/claude-opus-5-5".into(),
                region: "us".into(),
                input: None,
                output: Some(2.0),
                cache_read: None,
                cache_write: None,
                byok: true,
                fail_closed: true,
            },
        ];
        let other = row("gpt-oss", "model", None, None, 8);
        let _ = app.apply(Msg::Models(Ok(vec![
            row("architect.auto", "router", None, None, 8),
            own,
            other,
        ])));
        let ids = |app: &App| -> Vec<String> {
            app.sorted_models().iter().map(|m| m.id.clone()).collect()
        };
        assert_eq!(ids(&app).len(), 3);

        press(&mut app, &mut s, KeyCode::Char('f'));
        app.effective = Some("byok=true".into());
        let _ = app.apply(Msg::FilterCount(
            Some("byok=true".into()),
            Ok(vec!["byok-anthropic/claude-opus-5-5".into()]),
        ));
        assert_eq!(ids(&app), ["architect.auto", "claude-opus-5-5"]);
        press(&mut app, &mut s, KeyCode::Esc);
        assert_eq!(
            ids(&app),
            ["architect.auto", "claude-opus-5-5", "gpt-oss"],
            "esc drops the filter that was not saved"
        );
        press(&mut app, &mut s, KeyCode::Char('v'));
        app.effective = Some("byok=true".into());
        assert_eq!(
            ids(&app),
            ["architect.auto", "byok-anthropic/claude-opus-5-5"],
            "the flat view keeps only the offer that passes"
        );
    }

    #[test]
    fn s_opens_the_list_of_orders_and_a_choice_sorts_the_table() {
        let mut s = settings();
        let mut app = App::new(&s, false);
        let _ = app.go(Screen::Models, &s);
        let mut cheap = row("cheap", "model", Some(10.0), Some(0.1), 8);
        cheap.offers = 9;
        app.models = Load::Ready(vec![row("dear", "model", Some(90.0), Some(9.0), 8), cheap]);
        let first = |app: &App| app.sorted_models()[0].id.clone();
        assert_eq!(first(&app), "dear");
        press(&mut app, &mut s, KeyCode::Char('s'));
        assert_eq!(
            app.sorting,
            Some(0),
            "the cursor starts on the current order"
        );
        press(&mut app, &mut s, KeyCode::Down);
        press(&mut app, &mut s, KeyCode::Enter);
        assert_eq!((app.sort, app.sorting), (Sort::Price, None));
        assert_eq!(first(&app), "cheap");
        press(&mut app, &mut s, KeyCode::Char('s'));
        press(&mut app, &mut s, KeyCode::Char('n'));
        assert_eq!((app.sort, app.sorting), (Sort::Name, None));
        press(&mut app, &mut s, KeyCode::Char('s'));
        press(&mut app, &mut s, KeyCode::Char('o'));
        assert_eq!(first(&app), "cheap");
        press(&mut app, &mut s, KeyCode::Char('s'));
        press(&mut app, &mut s, KeyCode::Esc);
        assert_eq!((app.sort, app.sorting), (Sort::Offers, None));
        assert_eq!(app.screen, Screen::Models, "esc closes the list only");
    }

    #[test]
    fn a_names_the_selected_model_as_an_alias_and_a_bad_name_keeps_the_field_open() {
        let dir = std::env::temp_dir().join(format!("liquid-alias-{}", std::process::id()));
        let mut s = Settings::resolve(Config::default(), dir.join("config.toml"), |_| None);
        let mut app = App::new(&s, false);
        let _ = app.go(Screen::Models, &s);
        press(&mut app, &mut s, KeyCode::Char('a'));
        assert!(app.alias.is_none(), "no model to name yet");
        app.models = Load::Ready(vec![row("qwen3.8-max", "model", None, None, 8)]);
        press(&mut app, &mut s, KeyCode::Char('a'));
        for c in "Bad".chars() {
            press(&mut app, &mut s, KeyCode::Char(c));
        }
        press(&mut app, &mut s, KeyCode::Enter);
        let pick = app.alias.as_ref().expect("the field stays open");
        assert!(pick.error.is_some());
        for _ in 0..3 {
            press(&mut app, &mut s, KeyCode::Backspace);
        }
        for c in "deep".chars() {
            press(&mut app, &mut s, KeyCode::Char(c));
        }
        press(&mut app, &mut s, KeyCode::Enter);
        assert!(app.alias.is_none());
        assert_eq!(s.config.model_aliases["deep"], "qwen3.8-max");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn d_opens_the_details_of_the_model_and_esc_closes_them() {
        let mut s = settings();
        let mut app = App::new(&s, false);
        let _ = app.go(Screen::Models, &s);
        press(&mut app, &mut s, KeyCode::Char('d'));
        assert!(app.detail.is_none(), "nothing to show yet");
        app.models = Load::Ready(vec![row("m", "model", None, None, 8)]);
        press(&mut app, &mut s, KeyCode::Char('d'));
        assert_eq!(app.detail, Some(0));
        press(&mut app, &mut s, KeyCode::Down);
        assert_eq!(app.detail, Some(1));
        press(&mut app, &mut s, KeyCode::Esc);
        assert!(app.detail.is_none());
        assert_eq!(app.screen, Screen::Models);
    }

    #[test]
    fn f_opens_the_filters_in_the_screen_and_keeps_the_screen() {
        let mut s = settings();
        let mut app = App::new(&s, false);
        let _ = app.go(Screen::Models, &s);
        assert_eq!(
            press(&mut app, &mut s, KeyCode::Char('f')),
            Action::Load(vec![Want::Facets])
        );
        assert!(app.filters.is_some());
        assert_eq!(
            app.apply(Msg::Facets(Box::default())),
            Action::CountFilter(None)
        );
        press(&mut app, &mut s, KeyCode::Esc);
        assert!(app.filters.is_none());
        assert_eq!(app.screen, Screen::Models);
    }

    #[test]
    fn a_number_opens_its_screen_and_a_screen_asks_for_what_it_needs() {
        let mut s = settings();
        let mut app = App::new(&s, false);
        assert_eq!(
            press(&mut app, &mut s, KeyCode::Char('2')),
            Action::Load(vec![Want::Models])
        );
        assert_eq!(app.screen, Screen::Models);
        assert_eq!(press(&mut app, &mut s, KeyCode::Char('3')), Action::None);
        assert_eq!(press(&mut app, &mut s, KeyCode::Esc), Action::None);
        assert_eq!(app.screen, Screen::Home);
        assert_eq!(press(&mut app, &mut s, KeyCode::Esc), Action::Quit);
    }

    #[test]
    fn a_screen_that_needs_a_token_offers_the_sign_in() {
        let mut s = settings();
        let mut app = App::new(&s, false);
        press(&mut app, &mut s, KeyCode::Char('3'));
        assert_eq!(
            press(&mut app, &mut s, KeyCode::Enter),
            Action::SignIn { keys: false }
        );
        press(&mut app, &mut s, KeyCode::Char('4'));
        assert_eq!(
            press(&mut app, &mut s, KeyCode::Enter),
            Action::SignIn { keys: true }
        );
    }

    #[test]
    fn routers_stay_first_and_a_missing_value_sorts_last() {
        let s = settings();
        let mut app = App::new(&s, false);
        app.models = Load::Ready(vec![
            row("b", "model", Some(50.0), Some(2.0), 100),
            row("auto", "router", None, None, 1000),
            row("a", "model", None, Some(1.0), 200),
            row("c", "model", Some(70.0), None, 50),
        ]);
        let ids = |app: &App| {
            app.sorted_models()
                .iter()
                .map(|m| m.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&app), ["auto", "c", "b", "a"]);
        app.sort = Sort::Price;
        assert_eq!(ids(&app), ["auto", "a", "b", "c"]);
        app.sort = Sort::Window;
        assert_eq!(ids(&app), ["auto", "a", "b", "c"]);
    }

    #[test]
    fn models_that_the_guardrails_allow_come_first() {
        let s = settings();
        let mut app = App::new(&s, false);
        app.models = Load::Ready(vec![
            row("gpt-6", "model", Some(90.0), Some(2.0), 100),
            row("auto", "router", None, None, 1000),
            row("glm-5", "model", Some(30.0), Some(1.0), 200),
            row("qwen3", "model", Some(50.0), Some(1.0), 50),
        ]);
        let list: crate::api::GuardrailList = serde_json::from_value(serde_json::json!({
            "guardrails": [{
                "id": "g1", "name": "default", "all_keys": true, "is_default": true,
                "rules": {"excluded_models": ["gpt-*"]},
            }],
        }))
        .unwrap();
        app.guardrails = Load::Ready(Box::new(KeyGuardrails::new(list, None)));
        let ids: Vec<_> = app.sorted_models().iter().map(|m| m.id.clone()).collect();
        assert_eq!(ids, ["auto", "qwen3", "glm-5", "gpt-6"]);
    }

    #[test]
    fn enter_on_a_model_makes_it_the_default_and_keeps_it_after_a_sort() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Settings::resolve(Config::default(), dir.path().join("config.toml"), |_| None);
        let mut app = App::new(&s, false);
        app.screen = Screen::Models;
        app.models = Load::Ready(vec![row(
            "gpt-oss-120b",
            "model",
            Some(61.0),
            None,
            128_000,
        )]);
        press(&mut app, &mut s, KeyCode::Enter);
        assert!(app.rank.is_some(), "Enter asks for a ranking first");
        press(&mut app, &mut s, KeyCode::Enter);
        assert_eq!(s.model(), "gpt-oss-120b");
        assert!(app.rank.is_none());
    }

    #[test]
    fn a_ranking_is_saved_as_a_suffix_and_one_model_refuses_some() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Settings::resolve(Config::default(), dir.path().join("config.toml"), |_| None);
        let mut app = App::new(&s, false);
        app.screen = Screen::Models;
        app.models = Load::Ready(vec![row(
            "gpt-oss-120b",
            "model",
            Some(61.0),
            None,
            128_000,
        )]);
        press(&mut app, &mut s, KeyCode::Enter);
        press(&mut app, &mut s, KeyCode::Down);
        press(&mut app, &mut s, KeyCode::Down);
        press(&mut app, &mut s, KeyCode::Enter);
        assert_eq!(s.model(), "gpt-oss-120b:fastest");

        press(&mut app, &mut s, KeyCode::Enter);
        assert_eq!(
            app.rank.as_ref().map(|r| r.index),
            Some(2),
            "opens on the saved ranking"
        );
        press(&mut app, &mut s, KeyCode::Down);
        press(&mut app, &mut s, KeyCode::Enter);
        assert_eq!(
            s.model(),
            "gpt-oss-120b:fastest",
            "Smartest is refused for one model"
        );
        assert!(app.rank.is_some() && app.toast.is_some());
    }

    #[test]
    fn the_web_row_adds_the_web_word_to_the_saved_name() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Settings::resolve(Config::default(), dir.path().join("config.toml"), |_| None);
        let mut app = App::new(&s, false);
        app.web_available = true;
        app.screen = Screen::Models;
        app.models = Load::Ready(vec![row("architect.auto", "router", None, None, 128_000)]);
        press(&mut app, &mut s, KeyCode::Enter);
        press(&mut app, &mut s, KeyCode::Char('w'));
        press(&mut app, &mut s, KeyCode::Down);
        press(&mut app, &mut s, KeyCode::Down);
        press(&mut app, &mut s, KeyCode::Enter);
        assert_eq!(s.model(), "architect.auto:fastest+web");

        press(&mut app, &mut s, KeyCode::Enter);
        assert_eq!(
            app.rank.as_ref().map(|r| r.web),
            Some(true),
            "opens with it on"
        );
        // The last row toggles it off without closing the list.
        // It opens on Fastest, row 2. The web row is the last, row 7.
        for _ in 0..(RANKS.len() - 1) {
            press(&mut app, &mut s, KeyCode::Down);
        }
        press(&mut app, &mut s, KeyCode::Enter);
        assert!(app.rank.as_ref().is_some_and(|r| !r.web));
    }

    #[test]
    fn without_web_search_on_the_exchange_the_list_has_no_web_row_and_w_does_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Settings::resolve(Config::default(), dir.path().join("config.toml"), |_| None);
        let mut app = App::new(&s, false);
        app.screen = Screen::Models;
        app.models = Load::Ready(vec![row("architect.auto", "router", None, None, 128_000)]);
        press(&mut app, &mut s, KeyCode::Enter);
        press(&mut app, &mut s, KeyCode::Char('w'));
        assert!(app.rank.as_ref().is_some_and(|r| !r.web));
        // Up from Default wraps to the last row, which is Economy.
        press(&mut app, &mut s, KeyCode::Up);
        press(&mut app, &mut s, KeyCode::Enter);
        assert_eq!(s.model(), "architect.auto:economy");
    }

    #[test]
    fn a_settings_row_picks_its_own_model_and_delete_resets_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Settings::resolve(Config::default(), dir.path().join("config.toml"), |_| None);
        let mut app = App::new(&s, false);
        app.models = Load::Ready(vec![row("glm-5.3", "model", None, None, 128_000)]);
        let at = |key: &str| SETTINGS.iter().position(|x| x.key == key).unwrap();
        for (key, slot) in [
            ("subagent-model", ModelSlot::Subagent),
            ("auto-mode-model", ModelSlot::AutoMode),
        ] {
            app.go(Screen::Settings, &s);
            app.index = at(key);
            press(&mut app, &mut s, KeyCode::Enter);
            assert_eq!((app.screen, app.pick_for), (Screen::Models, slot));
            press(&mut app, &mut s, KeyCode::Enter);
            press(&mut app, &mut s, KeyCode::Enter);
            assert_eq!(s.model_of(slot), Some("glm-5.3"));
            assert_eq!(
                (app.screen, app.index, app.pick_for),
                (Screen::Settings, at(key), ModelSlot::Primary),
                "the pick goes back to its row"
            );
            press(&mut app, &mut s, KeyCode::Delete);
            assert_eq!(s.model_of(slot), None);
        }
        assert_eq!(s.config.model, None, "the primary model did not change");

        app.index = at("model");
        press(&mut app, &mut s, KeyCode::Delete);
        assert_eq!(
            s.model(),
            crate::config::DEFAULT_MODEL,
            "Delete leaves the primary row"
        );
        app.go(Screen::Models, &s);
        press(&mut app, &mut s, KeyCode::Enter);
        press(&mut app, &mut s, KeyCode::Enter);
        assert_eq!(s.config.model.as_deref(), Some("glm-5.3"));
        assert_eq!(s.config.subagent_model, None);
        assert_eq!(
            app.screen,
            Screen::Models,
            "a primary pick stays on the list"
        );
    }

    #[test]
    fn a_setting_steps_through_its_choices_and_wraps() {
        let mut s = settings();
        let rank = SETTINGS.iter().find(|x| x.key == "rank").unwrap();
        cycle_setting(&mut s, rank, true).unwrap();
        assert_eq!(s.config.rank.as_deref(), Some("premium"));
        cycle_setting(&mut s, rank, false).unwrap();
        assert_eq!(s.config.rank, None);
        cycle_setting(&mut s, rank, false).unwrap();
        assert_eq!(s.config.rank.as_deref(), Some("cheapest"));
        let cap = SETTINGS.iter().find(|x| x.key == "cap").unwrap();
        s.config.cap_usd = Some(0.5);
        cycle_setting(&mut s, cap, true).unwrap();
        assert_eq!(s.config.cap_usd, Some(1.0));
        s.config.cap_usd = Some(5.0);
        cycle_setting(&mut s, cap, true).unwrap();
        assert_eq!(s.config.cap_usd, None);
    }

    #[test]
    fn every_screen_setting_is_a_setting_that_options_can_set_and_show() {
        for setting in SETTINGS {
            assert!(options::KEYS.contains(&setting.key), "{}", setting.key);
            let mut s = settings();
            for choice in setting.choices {
                if setting.key != "cap" {
                    options::set(&mut s, setting.key, choice)
                        .unwrap_or_else(|e| panic!("{} = {choice}: {e:#}", setting.key));
                } else {
                    cycle_setting(&mut s, setting, true).unwrap();
                }
            }
            assert!(
                !setting_value(&s, setting.key).is_empty(),
                "{} shows no value",
                setting.key
            );
        }
    }

    #[test]
    fn stepping_a_setting_reaches_every_choice_and_reads_it_back() {
        for setting in SETTINGS.iter().filter(|s| !s.choices.is_empty()) {
            let mut s = settings();
            let mut seen = vec![];
            for _ in 0..setting.choices.len() {
                cycle_setting(&mut s, setting, true).unwrap();
                let at = current_choice(&s, setting);
                assert!(at.is_some(), "{} does not read its value back", setting.key);
                seen.push(at.unwrap());
            }
            seen.sort_unstable();
            let all: Vec<usize> = (0..setting.choices.len()).collect();
            assert_eq!(seen, all, "{}", setting.key);
        }
    }

    #[test]
    fn the_palette_finds_by_letters_in_order_and_runs_the_match() {
        let mut s = settings();
        let mut app = App::new(&s, false);
        press(&mut app, &mut s, KeyCode::Char('/'));
        for c in "wrk".chars() {
            press(&mut app, &mut s, KeyCode::Char(c));
        }
        let top = app.palette_matches(&s);
        assert_eq!(
            top.first().map(|i| i.jump.clone()),
            Some(Jump::Go(Screen::Workspace))
        );
        press(&mut app, &mut s, KeyCode::Enter);
        assert!(app.palette.is_none());
        assert_eq!(app.screen, Screen::Workspace);
        assert!(fuzzy("zzz", "workspace").is_none());
    }

    #[test]
    fn a_missing_tool_waits_for_a_yes_before_it_installs() {
        let mut s = settings();
        let mut app = App::new(&s, false);
        let tool = crate::harness::find("opencode").unwrap();
        app.tools = vec![(tool, false)];
        app.index = app
            .home_rows()
            .iter()
            .position(|row| matches!(row, HomeRow::Tool(..)))
            .unwrap();
        assert_eq!(press(&mut app, &mut s, KeyCode::Enter), Action::None);
        assert!(app.confirm.is_some());
        assert_eq!(press(&mut app, &mut s, KeyCode::Char('n')), Action::None);
        assert!(app.confirm.is_none());
        press(&mut app, &mut s, KeyCode::Enter);
        assert_eq!(
            press(&mut app, &mut s, KeyCode::Char('y')),
            Action::Install("opencode")
        );
    }

    #[test]
    fn a_revoke_waits_for_a_yes() {
        let mut s = settings();
        s.config.cli_token = Some("t".into());
        s.config.cli_scopes = vec![Scope::Keys];
        let mut app = App::new(&s, false);
        app.screen = Screen::Keys;
        app.keys = Load::Ready(vec![
            serde_json::from_value(serde_json::json!({
                "key_id": "k1", "name": "laptop", "created_at": "2026-01-01T00:00:00Z",
                "revoked_at": null, "last_used_at": null, "expires_at": null,
                "spend_limit_usd": null, "spend_limit_period": null,
            }))
            .unwrap(),
        ]);
        assert_eq!(press(&mut app, &mut s, KeyCode::Char('r')), Action::None);
        assert!(app.confirm.is_some());
        assert_eq!(press(&mut app, &mut s, KeyCode::Char('n')), Action::None);
        assert!(app.confirm.is_none());
        press(&mut app, &mut s, KeyCode::Char('r'));
        assert_eq!(
            press(&mut app, &mut s, KeyCode::Char('y')),
            Action::Revoke("k1".into())
        );
    }

    #[test]
    fn the_mcp_screen_sets_up_the_agent_under_the_cursor() {
        let mut s = settings();
        let mut app = App::new(&s, false);
        let _ = app.go(Screen::Mcp, &s);
        app.mcp = vec![
            McpRow {
                client: Client::ClaudeCode,
                installed: true,
                added: false,
            },
            McpRow {
                client: Client::Codex,
                installed: true,
                added: true,
            },
        ];
        assert_eq!(app.count(&s), 2);
        assert_eq!(
            press(&mut app, &mut s, KeyCode::Enter),
            Action::McpSetup {
                client: Client::ClaudeCode,
                stdio: false
            }
        );
        assert_eq!(press(&mut app, &mut s, KeyCode::Char('r')), Action::None);
        assert!(app.confirm.is_none(), "nothing to remove yet");
        press(&mut app, &mut s, KeyCode::Down);
        assert_eq!(press(&mut app, &mut s, KeyCode::Char('r')), Action::None);
        assert_eq!(
            press(&mut app, &mut s, KeyCode::Char('y')),
            Action::McpRemove(Client::Codex)
        );
        assert_eq!(
            press(&mut app, &mut s, KeyCode::Char('s')),
            Action::McpSetup {
                client: Client::Codex,
                stdio: true
            }
        );
    }

    #[test]
    fn w_lists_the_saved_workspaces_and_enter_switches() {
        let mut s = settings();
        let (mut app, _) = (App::new(&s, false), ());
        press(&mut app, &mut s, KeyCode::Char('w'));
        assert!(app.switch.is_none(), "one workspace has nothing to choose");

        s.config.sign_in(
            "acme",
            crate::config::SavedToken {
                token: "lqc_a".into(),
                scopes: vec![],
                expires_at: None,
            },
        );
        s.config.sign_in(
            "home",
            crate::config::SavedToken {
                token: "lqc_h".into(),
                scopes: vec![],
                expires_at: None,
            },
        );
        press(&mut app, &mut s, KeyCode::Char('w'));
        assert_eq!(app.switch.as_ref().map(|p| p.rows.len()), Some(2));
        press(&mut app, &mut s, KeyCode::Up);
        assert_eq!(
            press(&mut app, &mut s, KeyCode::Enter),
            Action::Switch("acme".into())
        );
        assert!(app.switch.is_none());

        press(&mut app, &mut s, KeyCode::Char('w'));
        press(&mut app, &mut s, KeyCode::Char('j'));
        assert_eq!(
            press(&mut app, &mut s, KeyCode::Enter),
            Action::SignIn { keys: false }
        );
    }
}
