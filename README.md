# Arc CLI

[![CI](https://github.com/architect-xyz/arc-cli/actions/workflows/ci.yml/badge.svg)](https://github.com/architect-xyz/arc-cli/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)

`arc` runs the coding agent that you already use on
[Architect Inference](https://inference.ai.exchange), an auction exchange for
LLM inference. Providers post standing offers. The exchange ranks the eligible
offers for each request, fixes a price cap before the first token, and charges
for the tokens that the request used.

- **One command for each agent.** `arc claude`, `arc codex`, `arc opencode` and
  more. `arc` sets the base URL, the key and the model for that process only.
- **Your files stay yours.** A terminal agent gets the key in its environment.
- **Spending limits.** Set a cap for a request, and see the charge when the
  session ends.
- **One place for the account.** Keys, balance, usage, models and receipts, from
  commands or from a menu.

## Install

macOS and Linux, Intel and Arm:

```bash
curl -fsSL https://inference.ai.exchange/cli/install.sh | bash
```

`arc update` installs the newest version.

## Quick start

```bash
arc login     # sign in with the browser
arc claude    # start Claude Code on the exchange
arc           # open the menu
```

Run `arc tools` to list every agent, app and library that `arc` can set up, and
`arc --help` for every command.

## Documentation

| Document                                     | Content                                                       |
| -------------------------------------------- | ------------------------------------------------------------- |
| [Guide](docs/guide.md)                       | Commands, the menu, desktop apps, settings, keys and privacy. |
| [Architecture](docs/architecture.md)         | Source layout and vocabulary.                                 |
| [Recipes](recipes/README.md)                 | The format of the tool setups.                                |
| [Changelog](CHANGELOG.md)                    | Changes in each release.                                      |
| [`AGENTS.md`](AGENTS.md)                     | Rules for coding agents that change this repository.          |

## Build from source

You need [rustup](https://rustup.rs). It reads the toolchain from
[`rust-toolchain.toml`](rust-toolchain.toml).

```bash
cargo build --release    # the binary is target/release/arc
```

With [`just`](https://github.com/casey/just):

```bash
just run claude    # run this checkout
just check         # format, test and lint, as CI does
```

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md). Report a security problem as
[SECURITY.md](SECURITY.md) says, not in an issue.

## License

[Apache-2.0](LICENSE)
