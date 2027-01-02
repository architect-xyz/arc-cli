//! Rows that a person names by the start of an id.

use anyhow::{Result, bail};
use serde_json::Value;

/// Finds the one row with an id that starts with `typed`.
pub fn find(rows: Vec<Value>, id: fn(&Value) -> &Value, typed: &str, what: &str) -> Result<Value> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        bail!("name the {what} by its id");
    }
    let mut found = rows
        .into_iter()
        .filter(|row| id(row).as_str().is_some_and(|id| id.starts_with(&typed)));
    match (found.next(), found.next()) {
        (Some(one), None) => Ok(one),
        (None, _) => bail!("no {what} has an id that starts with {typed:?}"),
        (Some(_), Some(_)) => bail!("more than one {what} starts with {typed:?}: type more of it"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_start_of_an_id_finds_one_row_or_none() {
        let rows = || vec![json!({ "id": "ab12" }), json!({ "id": "ab34" })];
        let by = |typed| find(rows(), |row| &row["id"], typed, "request");
        assert_eq!(by("AB3").unwrap()["id"], "ab34");
        assert!(by("ab").unwrap_err().to_string().contains("more than one"));
        assert!(by("c").unwrap_err().to_string().contains("no request"));
        assert!(by(" ").is_err());
    }
}
