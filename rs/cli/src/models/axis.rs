//! The rankings that a model name can take as a `:suffix`, and which names
//! refuse which.

/// One ranking: the suffix, a label, and what it does.
pub struct Rank {
    pub id: &'static str,
    pub label: &'static str,
    pub text: &'static str,
}

/// Every ranking, in the order of the pickers.
pub const RANKS: &[Rank] = &[
    Rank {
        id: "cheapest",
        label: "Cheapest",
        text: "lowest price",
    },
    Rank {
        id: "fastest",
        label: "Fastest",
        text: "highest output speed",
    },
    Rank {
        id: "smartest",
        label: "Smartest",
        text: "highest score; needs a cap",
    },
    Rank {
        id: "premium",
        label: "Premium",
        text: "Auto, leaning to score",
    },
    Rank {
        id: "balanced",
        label: "Balanced",
        text: "Auto, score against price",
    },
    Rank {
        id: "economy",
        label: "Economy",
        text: "Auto, leaning to price",
    },
];

const PREFERENCES: [&str; 3] = ["premium", "balanced", "economy"];

/// The word that turns on the exchange's web search (Beta). It is not a
/// ranking, so it combines with one: `architect.auto:smartest+web`.
pub const WEB: &str = "web";

/// The namespaces of the names that are not models: `collection:deepseek` and
/// `preset:fast`. A word after a namespace is a name and not a suffix, so
/// `collection:fastest` is a collection and not the name `collection` with the
/// `fastest` ranking.
const NAMESPACES: [&str; 2] = ["collection", "preset"];

/// Whether a pick searches the web when the saved name is for another model.
/// A saved name for the same model keeps its own choice.
pub fn web_default(saved: &str, id: &str) -> bool {
    let (base, _, web) = split_suffix(saved);
    if base == id || base.replace('.', "/") == id {
        web
    } else {
        true
    }
}

/// Splits `name:ranking`, `name:web` and `name:ranking+web` as the exchange
/// does. The suffix counts only when each word is a ranking or `web`, no word
/// repeats, there is at most one ranking, and a name remains before it. A name
/// that is only a namespace has no suffix.
pub fn split_suffix(name: &str) -> (&str, Option<&'static str>, bool) {
    let name = name.trim();
    let whole = (name, None, false);
    let Some((base, suffix)) = name.rsplit_once(':') else {
        return whole;
    };
    if base.trim().is_empty() || NAMESPACES.contains(&base.trim()) {
        return whole;
    }
    let (mut ranking, mut web) = (None, false);
    for word in suffix.split('+') {
        if word == WEB && !web {
            web = true;
        } else if let Some(rank) = RANKS.iter().find(|rank| rank.id == word)
            && ranking.is_none()
        {
            ranking = Some(rank.id);
        } else {
            return whole;
        }
    }
    (base.trim(), ranking, web)
}

/// Splits `name:ranking` into the name and the ranking. A `web` word is
/// dropped.
pub fn split(name: &str) -> (&str, Option<&'static str>) {
    let (base, ranking, _) = split_suffix(name);
    (base, ranking)
}

/// Joins a name, a ranking and the web word into a model name.
pub fn with_suffix(base: &str, ranking: Option<&str>, web: bool) -> String {
    match (ranking, web) {
        (None, false) => base.to_string(),
        (Some(ranking), false) => format!("{base}:{ranking}"),
        (None, true) => format!("{base}:{WEB}"),
        (Some(ranking), true) => format!("{base}:{ranking}+{WEB}"),
    }
}

pub fn is_preference(ranking: &str) -> bool {
    PREFERENCES.contains(&ranking)
}

/// Why the exchange refuses `ranking` for a name, or `None` when it accepts.
/// One model has one score and no Auto ranking.
pub fn refusal(single_model: bool, ranking: &str) -> Option<&'static str> {
    if !single_model {
        return None;
    }
    match ranking {
        "smartest" => Some("one model has one score"),
        r if is_preference(r) => Some("Auto needs several models"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suffix_counts_only_when_it_is_exactly_a_ranking() {
        assert_eq!(split("deepseek:fastest"), ("deepseek", Some("fastest")));
        assert_eq!(split("llama3:8b"), ("llama3:8b", None));
        assert_eq!(split("llama3:Fastest"), ("llama3:Fastest", None));
        assert_eq!(split(":fastest"), (":fastest", None));
        assert_eq!(
            split("architect.auto:economy"),
            ("architect.auto", Some("economy"))
        );
    }

    #[test]
    fn a_suffix_is_written_back_in_one_order() {
        assert_eq!(with_suffix("deepseek", None, true), "deepseek:web");
        assert_eq!(
            with_suffix("architect.auto", Some("smartest"), true),
            "architect.auto:smartest+web"
        );
        assert_eq!(with_suffix("llama3:8b", None, false), "llama3:8b");
    }

    #[test]
    fn one_model_refuses_smartest_and_the_auto_rankings() {
        assert!(refusal(true, "smartest").is_some());
        assert!(refusal(true, "balanced").is_some());
        assert!(refusal(true, "cheapest").is_none());
        assert!(refusal(true, "fastest").is_none());
        assert!(RANKS.iter().all(|r| refusal(false, r.id).is_none()));
    }

    #[test]
    fn a_new_pick_searches_and_a_saved_choice_for_the_same_model_stays() {
        assert!(web_default("", "deepseek/v4"));
        assert!(web_default("other:fastest", "deepseek/v4"));
        assert!(!web_default("deepseek/v4:fastest", "deepseek/v4"));
        assert!(web_default("deepseek/v4:fastest+web", "deepseek/v4"));
        assert!(!web_default("architect.auto", "architect/auto"));
    }
}
