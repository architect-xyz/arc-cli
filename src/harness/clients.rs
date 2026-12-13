// `build.rs` includes this file to check the recipes, so it holds data only:
// no `use`, no `crate::` path.

/// A client that reads its endpoint and more than one credential from the
/// environment. When the endpoint is the exchange, the client sends each
/// credential that it finds, so a credential that the person keeps for
/// another service reaches the exchange. A plan or a recipe that sets one of
/// `base_url` must give each of `credentials` a value: the key, or an empty
/// value. An empty value is the same as no value for these clients.
pub struct Client {
    /// The variables that point the client at an endpoint.
    pub base_url: &'static [&'static str],
    /// The variables that the client reads a credential from.
    pub credentials: &'static [&'static str],
}

pub const CLIENTS: &[Client] = &[
    // Claude Code sends `ANTHROPIC_API_KEY` as `x-api-key` next to the token
    // of `ANTHROPIC_AUTH_TOKEN`.
    Client {
        base_url: &["ANTHROPIC_BASE_URL"],
        credentials: &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"],
    },
    // The GitHub Copilot CLI sends the token or the output of the command in
    // place of `COPILOT_PROVIDER_API_KEY`.
    Client {
        base_url: &["COPILOT_PROVIDER_BASE_URL"],
        credentials: &[
            "COPILOT_PROVIDER_API_KEY",
            "COPILOT_PROVIDER_BEARER_TOKEN",
            "COPILOT_PROVIDER_API_KEY_COMMAND",
        ],
    },
];
