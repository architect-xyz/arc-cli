//! The settings of a folder that a builder may publish on a project page.
//!
//! The text is public and others copy it. `arc` removes the entries that
//! pick a workspace, run a command or copy files on the reader's computer, so
//! the reader's CLI never takes them from a page. The exchange checks the same
//! rules again and refuses the text if one is left.

use anyhow::{Context, Result, bail};
use toml::{Table, Value};

/// The most characters that the exchange accepts.
pub const MAX_CHARS: usize = 2000;

/// Entries that never leave the computer, as dotted paths.
const REMOVED: [&str; 4] = [
    "workspace",
    "exchange_project",
    "worktree.setup",
    "worktree.copy",
];

/// Words in a key that mark a secret.
const SECRET_WORDS: [&str; 5] = ["key", "token", "secret", "password", "credential"];

/// What `arc` would publish from the text of a project file: the file
/// without the removed entries, as TOML. An empty string means that nothing is
/// left to publish.
pub fn shareable(file: &str) -> Result<String> {
    let mut table: Table = file.parse().context("the project file is not valid TOML")?;
    for path in REMOVED {
        remove(&mut table, &path.split('.').collect::<Vec<_>>());
    }
    if let Some(path) = secret(&table, "") {
        bail!("`{path}` looks like a secret: remove it from the file before you publish");
    }
    if table.is_empty() {
        return Ok(String::new());
    }
    let text = toml::to_string(&table).context("cannot write the settings")?;
    let text = text.trim().to_string();
    if text.chars().count() > MAX_CHARS {
        bail!(
            "the settings have {} characters and a page holds {MAX_CHARS} at most",
            text.chars().count()
        );
    }
    Ok(text)
}

fn remove(table: &mut Table, path: &[&str]) {
    let [name, rest @ ..] = path else { return };
    if rest.is_empty() {
        table.remove(*name);
        return;
    }
    if let Some(Value::Table(inner)) = table.get_mut(*name) {
        remove(inner, rest);
        if inner.is_empty() {
            table.remove(*name);
        }
    }
}

fn secret(table: &Table, prefix: &str) -> Option<String> {
    for (name, value) in table {
        let path = format!("{prefix}{name}");
        let lower = name.to_lowercase();
        if SECRET_WORDS.iter().any(|word| lower.contains(word)) {
            return Some(path);
        }
        if let Value::Table(inner) = value
            && let Some(found) = secret(inner, &format!("{path}."))
        {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entries_that_run_code_or_pick_a_workspace_are_removed() {
        let file = r#"
rank = "economy"
workspace = "acme"
exchange_project = { slug = "corelight", tag = "corelight" }

[worktree]
enabled = true
base = "main"
copy = [".env"]
setup = "npm ci"
"#;
        let text = shareable(file).unwrap();
        let table: Table = text.parse().unwrap();
        assert_eq!(table["rank"].as_str(), Some("economy"));
        assert_eq!(table["worktree"]["base"].as_str(), Some("main"));
        for gone in ["workspace", "exchange_project"] {
            assert!(!table.contains_key(gone), "{gone}");
        }
        assert!(table["worktree"].get("setup").is_none());
        assert!(table["worktree"].get("copy").is_none());
    }

    #[test]
    fn a_table_that_empties_goes_with_its_last_entry() {
        let text = shareable("rank = \"fast\"\n[worktree]\nsetup = \"make\"").unwrap();
        assert!(!text.contains("worktree"), "{text}");
    }

    #[test]
    fn a_file_with_only_removed_entries_has_nothing_to_publish() {
        assert_eq!(shareable("workspace = \"acme\"").unwrap(), "");
        assert_eq!(shareable("").unwrap(), "");
    }

    #[test]
    fn a_secret_or_a_broken_file_or_a_long_file_is_refused() {
        assert!(shareable("api_key = \"x\"").is_err());
        assert!(shareable("[auth]\nAccessToken = \"x\"").is_err());
        assert!(shareable("rank = ").is_err());
        let long = format!("rules = \"{}\"", "a".repeat(MAX_CHARS));
        assert!(shareable(&long).is_err());
    }
}
