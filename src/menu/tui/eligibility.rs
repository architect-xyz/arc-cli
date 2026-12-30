//! Which models the guardrails of a key allow. The exchange applies the
//! guardrails when it ranks offers. This module reads the same rules from the
//! account gateway, so the model list can show what a key can buy before a
//! request is refused.
//!
//! The check covers the rules that the model list has the data for: excluded
//! and allowed models, creators, and the output price. The exchange stays the
//! authority, because other rules (providers, regions, retention) depend on
//! each offer.

use super::data::ModelRow;
use crate::api::{Guardrail, GuardrailList};
use serde_json::Value;

/// Where a guardrail that applies to the key comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The default guardrail of the organization above the workspace.
    Inherited,
    /// A guardrail that covers every key of the workspace.
    Workspace,
    /// A guardrail that is assigned to this key.
    Key,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Inherited => "organization",
            Self::Workspace => "all keys",
            Self::Key => "this key",
        }
    }
}

/// The guardrails of one workspace, and what they mean for the saved key.
#[derive(Debug, Clone)]
pub struct KeyGuardrails {
    pub list: GuardrailList,
    /// The id of the saved API key, when the workspace assigns it a guardrail.
    /// A key with no assignment has only the guardrails that cover every key.
    pub key_id: Option<String>,
    limits: Limits,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Limits {
    excluded_models: Vec<String>,
    /// One list for each guardrail that names one. A model must pass them all.
    allowed_models: Vec<Vec<String>>,
    allowed_creators: Vec<Vec<String>>,
    max_output_usd_per_mtok: Option<f64>,
}

impl KeyGuardrails {
    /// `api_key` is the saved key. Its text holds the key id as `-<id>-`.
    pub fn new(list: GuardrailList, api_key: Option<&str>) -> Self {
        let key_id = api_key.and_then(|key| {
            list.key_assignments
                .iter()
                .find(|a| key.contains(&format!("-{}-", a.key_id)))
                .map(|a| a.key_id.clone())
        });
        let mut me = Self {
            list,
            key_id,
            limits: Limits::default(),
        };
        let mut limits = Limits::default();
        for (guardrail, _) in me.applicable() {
            limits.add(&guardrail.rules);
        }
        me.limits = limits;
        me
    }

    /// The guardrails that cover the saved key, with where each comes from.
    pub fn applicable(&self) -> Vec<(&Guardrail, Source)> {
        let assigned = self.key_id.as_deref().and_then(|id| {
            self.list
                .key_assignments
                .iter()
                .find(|a| a.key_id == id)
                .map(|a| a.guardrail_id.as_str())
        });
        let mut found: Vec<(&Guardrail, Source)> = vec![];
        if let Some(inherited) = &self.list.inherited {
            found.push((inherited, Source::Inherited));
        }
        for guardrail in &self.list.guardrails {
            if guardrail.all_keys {
                found.push((guardrail, Source::Workspace));
            } else if assigned == Some(guardrail.id.as_str()) {
                found.push((guardrail, Source::Key));
            }
        }
        found
    }

    /// Why the saved key cannot buy the model, or `None` when it can.
    pub fn refusal(&self, row: &ModelRow) -> Option<String> {
        if row.kind == "router" {
            return None;
        }
        self.limits.refusal(row)
    }
}

impl Limits {
    fn add(&mut self, rules: &Value) {
        let list = |name: &str| -> Vec<String> {
            rules
                .get(name)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };
        self.excluded_models.extend(list("excluded_models"));
        for (name, into) in [
            ("allowed_models", &mut self.allowed_models),
            ("allowed_creators", &mut self.allowed_creators),
        ] {
            let names = list(name);
            if !names.is_empty() && !names.iter().any(|n| n == "*") {
                into.push(names);
            }
        }
        if let Some(max) = rules.get("max_output_usd_per_mtok").and_then(Value::as_f64) {
            self.max_output_usd_per_mtok =
                Some(self.max_output_usd_per_mtok.map_or(max, |m| m.min(max)));
        }
    }

    fn refusal(&self, row: &ModelRow) -> Option<String> {
        if let Some(pattern) = self.excluded_models.iter().find(|p| glob(p, &row.id)) {
            return Some(format!("excluded by the guardrail rule {pattern}"));
        }
        if self
            .allowed_models
            .iter()
            .any(|list| !list.iter().any(|p| glob(p, &row.id)))
        {
            return Some("not in the allowed models".to_string());
        }
        let known: Vec<&str> = [&row.maker, &row.creator]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        if let Some(maker) = known.first()
            && self.allowed_creators.iter().any(|list| {
                !list
                    .iter()
                    .any(|p| known.iter().any(|name| creator_matches(p, name)))
            })
        {
            return Some(format!("creator {maker} is not allowed"));
        }
        if let (Some(max), Some(price)) = (self.max_output_usd_per_mtok, row.out_price)
            && price > max
        {
            return Some(format!(
                "output price ${price:.2} per M is over the ${max:.2} limit"
            ));
        }
        None
    }
}

/// `*` matches any run of characters.
fn glob(pattern: &str, value: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    let [first, rest @ ..] = parts.as_slice() else {
        return false;
    };
    let Some(mut tail) = value.strip_prefix(first) else {
        return false;
    };
    let Some((last, middle)) = rest.split_last() else {
        return tail.is_empty();
    };
    for part in middle {
        match tail.find(part) {
            Some(at) => tail = &tail[at + part.len()..],
            None => return false,
        }
    }
    tail.ends_with(last)
}

/// Creators are written in different ways (`OpenAI`, `openai`), so the match
/// ignores letter case and punctuation.
fn creator_matches(pattern: &str, creator: &str) -> bool {
    let plain = |text: &str| {
        text.chars()
            .filter(|c| c.is_alphanumeric() || *c == '*')
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    glob(&plain(pattern), &plain(creator))
}

/// The rules of a guardrail as label and value, for the screen. Empty and
/// unset rules are left out.
pub fn rule_lines(rules: &Value) -> Vec<(String, String)> {
    let Some(object) = rules.as_object() else {
        return vec![];
    };
    object
        .iter()
        .filter_map(|(name, value)| {
            let text = match value {
                Value::Null => return None,
                Value::Array(items) if items.is_empty() => return None,
                Value::Array(items) => items
                    .iter()
                    .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
                    .collect::<Vec<_>>()
                    .join(", "),
                Value::String(text) if text.is_empty() => return None,
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            Some((name.replace('_', " "), text))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::KeyAssignment;
    use crate::menu::tui::data::ModelRow;
    use crate::models::market::UPTIME_DAYS;
    use serde_json::json;

    fn row(id: &str, maker: Option<&str>, price: Option<f64>) -> ModelRow {
        ModelRow {
            id: id.to_string(),
            kind: "model",
            window: 0,
            out_price: price,
            cache_read: None,
            cache_write: None,
            uptime: None,
            uptime_days: [None; UPTIME_DAYS],
            score: None,
            providers: 1,
            offers: 1,
            maker: maker.map(str::to_string),
            creator: None,
            offer_list: vec![],
            byok: false,
            parent: None,
        }
    }

    fn guardrail(id: &str, all_keys: bool, rules: Value) -> Guardrail {
        serde_json::from_value(json!({
            "id": id, "name": id, "rules": rules, "all_keys": all_keys,
        }))
        .unwrap()
    }

    fn list(guardrails: Vec<Guardrail>, assigned: Option<(&str, &str)>) -> GuardrailList {
        GuardrailList {
            guardrails,
            inherited: None,
            key_assignments: assigned
                .map(|(key_id, guardrail_id)| KeyAssignment {
                    key_id: key_id.to_string(),
                    guardrail_id: guardrail_id.to_string(),
                })
                .into_iter()
                .collect(),
        }
    }

    #[test]
    fn a_pattern_matches_with_stars() {
        assert!(glob("gpt-*", "gpt-6.1-sol"));
        assert!(glob("*-mini", "o4-mini"));
        assert!(glob("a*c*e", "abcde"));
        assert!(!glob("gpt-*", "claude-opus"));
        assert!(!glob("gpt", "gpt-6"));
    }

    #[test]
    fn a_workspace_default_and_the_key_guardrail_both_apply() {
        let all = guardrail("a", true, json!({"excluded_models": ["gpt-*"]}));
        let own = guardrail("b", false, json!({"max_output_usd_per_mtok": 5.0}));
        let other = guardrail("c", false, json!({"excluded_models": ["claude-*"]}));
        let guards = KeyGuardrails::new(
            list(vec![all, own, other], Some(("k1", "b"))),
            Some("lq-live-k1-secret"),
        );
        assert_eq!(guards.key_id.as_deref(), Some("k1"));
        assert_eq!(guards.applicable().len(), 2);
        assert!(guards.refusal(&row("gpt-6", None, Some(1.0))).is_some());
        assert!(
            guards
                .refusal(&row("claude-opus", None, Some(1.0)))
                .is_none()
        );
        assert!(
            guards
                .refusal(&row("claude-opus", None, Some(20.0)))
                .is_some()
        );
    }

    #[test]
    fn an_allowlist_keeps_only_the_listed_models_and_creators() {
        let allow = guardrail(
            "a",
            true,
            json!({"allowed_models": ["glm-*"], "allowed_creators": ["Z.ai"]}),
        );
        let guards = KeyGuardrails::new(list(vec![allow], None), None);
        assert!(
            guards
                .refusal(&row("glm-5.3", Some("Z.ai"), None))
                .is_none()
        );
        assert!(
            guards
                .refusal(&row("glm-5.3", Some("z-ai"), None))
                .is_none()
        );
        assert!(
            guards
                .refusal(&row("glm-5.3", Some("Other"), None))
                .is_some()
        );
        assert!(guards.refusal(&row("qwen3", Some("Z.ai"), None)).is_some());
    }

    #[test]
    fn an_allowlist_takes_the_id_of_a_creator_and_its_name() {
        let mut glm = row("glm-5.3", Some("Zhipu"), None);
        glm.creator = Some("zhipuai".into());
        for (allowed, refused) in [("zhipuai", false), ("Zhipu", false), ("openai", true)] {
            let allow = guardrail("a", true, json!({"allowed_creators": [allowed]}));
            let guards = KeyGuardrails::new(list(vec![allow], None), None);
            assert_eq!(guards.refusal(&glm).is_some(), refused, "{allowed}");
        }
    }

    #[test]
    fn a_router_model_is_always_eligible() {
        let all = guardrail("a", true, json!({"excluded_models": ["*"]}));
        let guards = KeyGuardrails::new(list(vec![all], None), None);
        let mut auto = row("architect.auto", None, None);
        auto.kind = "router";
        assert!(guards.refusal(&auto).is_none());
    }

    #[test]
    fn rule_lines_leave_out_unset_rules() {
        let lines = rule_lines(&json!({
            "excluded_models": ["gpt-*", "o4"],
            "allowed_providers": [],
            "cap_usd": 0.5,
            "ttft_ms": null,
        }));
        assert_eq!(
            lines,
            vec![
                ("cap usd".to_string(), "0.5".to_string()),
                ("excluded models".to_string(), "gpt-*, o4".to_string()),
            ]
        );
    }
}
