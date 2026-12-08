//! A scan for text that looks like a secret.
//!
//! The scan finds common shapes: API keys, tokens, private keys and password
//! assignments. It cannot find every secret. It makes the review easier, and
//! it holds a flagged prompt until the builder decides about it.

use regex::Regex;
use std::sync::LazyLock;

const REDACTED: &str = "[redacted]";

static PATTERNS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    [
        ("an API key", r"\b(?:sk|pk|rk)-[A-Za-z0-9_-]{16,}"),
        ("an AWS key", r"\bAKIA[0-9A-Z]{16}\b"),
        ("a GitHub token", r"\bgh[pousr]_[A-Za-z0-9]{20,}"),
        ("a Slack token", r"\bxox[abprs]-[A-Za-z0-9-]{10,}"),
        ("a private key", r"-----BEGIN [A-Z ]*PRIVATE KEY-----"),
        ("a bearer token", r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]{20,}"),
        (
            "a JWT",
            r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
        ),
        (
            "a password",
            r"(?i)\b(?:password|passwd|secret|api[_-]?key|token)\s*[:=]\s*\S{6,}",
        ),
        ("a long hex string", r"\b[0-9a-fA-F]{40,}\b"),
    ]
    .into_iter()
    .map(|(name, pattern)| (name, Regex::new(pattern).expect("a valid pattern")))
    .collect()
});

/// The kinds of secret that `text` seems to hold, each once.
pub fn scan(text: &str) -> Vec<String> {
    PATTERNS
        .iter()
        .filter(|(_, pattern)| pattern.is_match(text))
        .map(|(name, _)| (*name).to_string())
        .collect()
}

/// `text` with each match replaced by `[redacted]`.
pub fn redact(text: &str) -> String {
    PATTERNS
        .iter()
        .fold(text.to_string(), |text, (_, pattern)| {
            pattern.replace_all(&text, REDACTED).into_owned()
        })
}

#[cfg(test)]
mod tests {}
