//! Maps the old `LIQUID_*` environment names to the current names, so that a
//! shell or a script from before the rename keeps working.

use std::env;

const OLD: &str = "LIQUID_";
const NEW: &str = "INFERENCE_";
const PUBLIC_NEW: &str = "ARCHITECT_";

/// The settings that a person sets in a shell or in the config of another tool.
/// They take the public prefix `ARCHITECT_`, not `INFERENCE_`.
const PUBLIC: &[&str] = &["API_KEY", "BASE_URL"];

/// Copies each old name to its new name. A new name that is already set wins.
///
/// Call it first in `main`, before any other thread reads the environment. The
/// runtime of `#[tokio::main]` has started its workers by then, but they are
/// parked and read no variable.
pub fn adopt() {
    for (name, value) in env::vars_os() {
        let Some(new) = name.to_str().and_then(new_name) else {
            continue;
        };
        if env::var_os(&new).is_none() {
            // SAFETY: the caller runs this at the start of `main`, when no
            // thread reads the environment.
            unsafe { env::set_var(&new, value) };
        }
    }
}

fn new_name(old: &str) -> Option<String> {
    let rest = old.strip_prefix(OLD)?;
    let prefix = if PUBLIC.contains(&rest) {
        PUBLIC_NEW
    } else {
        NEW
    };
    Some(format!("{prefix}{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_public_setting_takes_the_public_prefix() {
        assert_eq!(new_name("LIQUID_API_KEY").unwrap(), "ARCHITECT_API_KEY");
        assert_eq!(new_name("LIQUID_BASE_URL").unwrap(), "ARCHITECT_BASE_URL");
        assert_eq!(new_name("LIQUID_UI").unwrap(), "INFERENCE_UI");
        assert_eq!(new_name("ARCHITECT_API_KEY"), None);
    }
}
