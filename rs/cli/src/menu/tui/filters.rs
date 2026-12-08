//! The filter editor of the full-screen interface: the same questions as
//! `arc model apply`, asked in a pane so that the person never leaves the
//! screen. Nothing here draws or waits.

use super::app::fuzzy;
use crate::models::wizard::{self, FILTERS, Options};
use crate::models::{Facets, filter};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::BTreeMap;

/// One value of a list.
pub struct PickItem {
    pub value: String,
    pub label: String,
}

/// The list that opens on a filter. Typing narrows it.
pub struct Picker {
    /// The filter this list sets, as an index into [`FILTERS`].
    pub filter: usize,
    pub items: Vec<PickItem>,
    /// A person may pick several values. Enter toggles, and esc applies.
    pub multi: bool,
    pub chosen: Vec<String>,
    pub query: String,
    pub index: usize,
}

impl Picker {
    /// The items that match the query, best match first. With no query, all of
    /// them in their own order.
    pub fn visible(&self) -> Vec<&PickItem> {
        if self.query.is_empty() {
            return self.items.iter().collect();
        }
        let mut hits: Vec<(f64, &PickItem)> = self
            .items
            .iter()
            .filter_map(|item| fuzzy(&self.query, &item.label).map(|score| (score, item)))
            .collect();
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
        hits.into_iter().map(|(_, item)| item).collect()
    }
}

pub struct FilterPane {
    pub values: BTreeMap<String, String>,
    pub index: usize,
    pub picker: Option<Picker>,
    /// What the last count or refusal said.
    pub note: Option<String>,
    /// The filter that the saved settings hold, to tell a change.
    saved: Option<String>,
}

/// What the app does after a key in the pane.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    None,
    Close,
    /// Write the filter to the settings. `None` removes it.
    Save(Option<String>),
    /// The values changed. Count the models that pass.
    Count(Option<String>),
}

impl FilterPane {
    pub fn new(saved: Option<&str>) -> Self {
        Self {
            values: saved.map(filter::parse).unwrap_or_default(),
            index: 0,
            picker: None,
            note: None,
            saved: saved.map(str::to_string),
        }
    }

    pub fn query(&self) -> Option<String> {
        wizard::query_of(&self.values).ok().flatten()
    }

    pub fn changed(&self) -> bool {
        self.query() != self.saved
    }

    /// Records that the settings now hold the pane's filter.
    pub fn saved(&mut self) {
        self.saved = self.query();
    }

    pub fn key(&mut self, key: KeyEvent, facets: &Facets, names: &[String]) -> Outcome {
        if self.picker.is_some() {
            return self.picker_key(key);
        }
        let rows = FILTERS.len();
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => Outcome::Close,
            KeyCode::Down | KeyCode::Char('j') => {
                self.index = (self.index + 1) % rows;
                Outcome::None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.index = (self.index + rows - 1) % rows;
                Outcome::None
            }
            KeyCode::Char('x') => {
                self.values.clear();
                self.note = None;
                Outcome::Count(None)
            }
            KeyCode::Char('s') => Outcome::Save(self.query()),
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ') => self.edit(facets, names),
            _ => Outcome::None,
        }
    }

    fn edit(&mut self, facets: &Facets, names: &[String]) -> Outcome {
        let filter = &FILTERS[self.index];
        let current = self.values.get(filter.key).cloned().unwrap_or_default();
        match wizard::options(filter, &current, facets, names) {
            Options::Flag => {
                let next = if current == "true" {
                    String::new()
                } else {
                    "true".to_string()
                };
                self.set(self.index, next)
            }
            Options::Empty(why) => {
                self.note = Some(format!("{why} The saved value stays."));
                Outcome::None
            }
            Options::List { items, multi } => {
                let chosen: Vec<String> = current
                    .split(',')
                    .filter(|c| !c.is_empty())
                    .map(str::to_string)
                    .collect();
                let index = items
                    .iter()
                    .position(|(value, _)| {
                        chosen.contains(value) || (chosen.is_empty() && !multi && value.is_empty())
                    })
                    .unwrap_or(0);
                self.picker = Some(Picker {
                    filter: self.index,
                    items: items
                        .into_iter()
                        .map(|(value, label)| PickItem { value, label })
                        .collect(),
                    multi,
                    chosen,
                    query: String::new(),
                    index,
                });
                Outcome::None
            }
        }
    }

    /// Sets a filter's value, unless the exchange would refuse the result.
    fn set(&mut self, filter: usize, value: String) -> Outcome {
        let key = FILTERS[filter].key;
        let mut trial = self.values.clone();
        if value.is_empty() {
            trial.remove(key);
        } else {
            trial.insert(key.to_string(), value);
        }
        match wizard::query_of(&trial) {
            Ok(query) => {
                self.values = trial;
                self.note = None;
                Outcome::Count(query)
            }
            Err(e) => {
                self.note = Some(format!("{e:#}"));
                Outcome::None
            }
        }
    }

    fn picker_key(&mut self, key: KeyEvent) -> Outcome {
        let Some(picker) = self.picker.as_mut() else {
            return Outcome::None;
        };
        let count = picker.visible().len();
        match key.code {
            KeyCode::Esc => {
                let Some(picker) = self.picker.take() else {
                    return Outcome::None;
                };
                if picker.multi {
                    return self.set(picker.filter, picker.chosen.join(","));
                }
            }
            KeyCode::Down => picker.index = (picker.index + 1) % count.max(1),
            KeyCode::Up => picker.index = (picker.index + count.max(1) - 1) % count.max(1),
            KeyCode::Backspace => {
                picker.query.pop();
                picker.index = 0;
            }
            KeyCode::Enter => {
                let Some(value) = picker.visible().get(picker.index).map(|i| i.value.clone())
                else {
                    return Outcome::None;
                };
                if picker.multi {
                    match picker.chosen.iter().position(|c| *c == value) {
                        Some(at) => {
                            picker.chosen.remove(at);
                        }
                        None => picker.chosen.push(value),
                    }
                } else {
                    let filter = picker.filter;
                    self.picker = None;
                    return self.set(filter, value);
                }
            }
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                picker.query.push(c);
                picker.index = 0;
            }
            _ => {}
        }
        Outcome::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(pane: &mut FilterPane, code: KeyCode, facets: &Facets) -> Outcome {
        pane.key(KeyEvent::new(code, KeyModifiers::NONE), facets, &[])
    }

    fn facets() -> Facets {
        Facets {
            families: vec![("claude".into(), 3), ("llama".into(), 1)],
            ..Facets::default()
        }
    }

    fn open(pane: &mut FilterPane, key: &str, facets: &Facets) {
        pane.index = FILTERS.iter().position(|f| f.key == key).unwrap();
        press(pane, KeyCode::Enter, facets);
    }

    #[test]
    fn a_family_list_narrows_as_the_person_types_and_enter_toggles() {
        let facets = facets();
        let mut pane = FilterPane::new(None);
        open(&mut pane, "family", &facets);
        for c in "cla".chars() {
            press(&mut pane, KeyCode::Char(c), &facets);
        }
        let labels: Vec<String> = pane
            .picker
            .as_ref()
            .unwrap()
            .visible()
            .iter()
            .map(|i| i.value.clone())
            .collect();
        assert_eq!(labels, ["claude"]);
        press(&mut pane, KeyCode::Enter, &facets);
        assert_eq!(
            press(&mut pane, KeyCode::Esc, &facets),
            Outcome::Count(Some("family=claude".into()))
        );
        assert!(pane.picker.is_none());
        assert!(pane.changed());
    }

    #[test]
    fn a_single_choice_sets_at_once_and_any_removes_it() {
        let facets = Facets::default();
        let mut pane = FilterPane::new(Some("cost_tier=low"));
        open(&mut pane, "cost_tier", &facets);
        let picker = pane.picker.as_mut().unwrap();
        assert_eq!(picker.visible()[picker.index].value, "low");
        assert_eq!(picker.visible()[0].label, "Any");
        picker.index = 0;
        assert_eq!(
            press(&mut pane, KeyCode::Enter, &facets),
            Outcome::Count(None)
        );
        assert!(pane.values.is_empty());
    }

    #[test]
    fn a_flag_flips_and_clear_empties_every_value() {
        let facets = Facets::default();
        let mut pane = FilterPane::new(None);
        pane.index = FILTERS.iter().position(|f| f.key == "byok").unwrap();
        assert_eq!(
            press(&mut pane, KeyCode::Enter, &facets),
            Outcome::Count(Some("byok=true".into()))
        );
        assert_eq!(
            press(&mut pane, KeyCode::Char('x'), &facets),
            Outcome::Count(None)
        );
        assert!(pane.values.is_empty());
    }

    #[test]
    fn a_list_with_nothing_to_pick_keeps_the_saved_value_and_says_why() {
        let facets = Facets::default();
        let mut pane = FilterPane::new(Some("family=claude"));
        open(&mut pane, "family", &facets);
        assert!(pane.picker.is_none());
        assert!(pane.note.is_some());
        assert_eq!(pane.values["family"], "claude");
    }

    #[test]
    fn s_saves_the_query_and_esc_closes() {
        let facets = Facets::default();
        let mut pane = FilterPane::new(Some("cost_tier=low"));
        assert_eq!(
            press(&mut pane, KeyCode::Char('s'), &facets),
            Outcome::Save(Some("cost_tier=low".into()))
        );
        assert_eq!(press(&mut pane, KeyCode::Esc, &facets), Outcome::Close);
    }
}
