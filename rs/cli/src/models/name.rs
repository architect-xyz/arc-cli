//! Names that a request can put in `model`.

use super::axis;

/// The cap, in USD, that a client sends when its user set none and the name
/// needs a price bound. `architect.auto` has a cap of its own, so a client sends
/// none with it.
pub const DEFAULT_AUTO_CAP_USD: f64 = 1.0;

/// Returns the name the exchange knows for what a person typed.
///
/// The exchange spells its router models with a dot, such as `architect.auto`.
/// A person may write `architect/auto`, as in a `provider/model` pair. An
/// `architect/` or `liquid/` prefix is the router namespace and is never the start of a model
/// name, so it is safe to rewrite. Other slashes belong to the model name.
pub fn normalize(input: &str) -> String {
    let name = input.trim();
    // `liquid.` and `liquid/` are the names before the rename.
    for prefix in ["architect/", "liquid/", "liquid."] {
        if let Some(rest) = name.strip_prefix(prefix).filter(|rest| !rest.is_empty()) {
            return format!("architect.{rest}");
        }
    }
    name.to_string()
}

/// Whether the name needs a price bound that the client must send.
///
/// The `:smartest` suffix ranks by score, which is Auto mode version 4, so it
/// needs a price bound on any name. The `:premium`, `:balanced` and `:economy`
/// suffixes rank by Auto, so they need one too, except on a router model such
/// as `architect.auto`, which has a cap of its own. `:fastest` and `:cheapest`
/// need none. A `+web` word changes none of this.
pub fn is_auto(name: &str) -> bool {
    match axis::split(name) {
        (_, Some("smartest")) => true,
        (base, Some(ranking)) if axis::is_preference(ranking) => !base.starts_with("architect."),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_collection_or_preset_name_needs_a_bound_only_for_a_ranking_that_asks() {
        assert!(!is_auto("collection:deepseek"));
        assert!(!is_auto("collection:deepseek:fastest"));
        assert!(is_auto("collection:deepseek:smartest"));
        assert!(is_auto("preset:fast:balanced"));
        assert!(!is_auto("collection:smartest"));
    }
}
