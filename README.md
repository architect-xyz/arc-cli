<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg">
    <img alt="Architect" src="docs/assets/banner-light.svg" width="640">
  </picture>
</p>

<h1 align="center">Arc CLI</h1>

<p align="center">
  Run the coding agent that you already use on
  <a href="https://inference.ai.exchange">Architect Inference</a>.
</p>

<p align="center">
  <a href="https://github.com/architect-xyz/arc-cli/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/architect-xyz/arc-cli/actions/workflows/ci.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-Apache--2.0-blue"></a>
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-macOS%20%7C%20Linux-lightgrey">
</p>

Architect Inference is an auction exchange for LLM inference. Providers post
standing offers. The exchange ranks the eligible offers for each request, fixes
a price cap before the first token, and charges for the tokens that the request
used.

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

The installer checks the checksum of the download and puts `arc` in
`~/.local/bin`. `arc update` installs the newest version.

Homebrew (macOS and Linux):

```bash
brew install architect-xyz/tap/arc
```

Cargo (the crate is `architect-arc`, and it installs the command `arc`):

```bash
cargo install architect-arc --locked     # builds from source; needs Rust 1.91 or newer
cargo binstall architect-arc             # downloads the release build; needs cargo-binstall
```

A copy that Homebrew or cargo installed is not changed by `arc update`.
`arc update` prints the command that updates it: `brew upgrade architect-xyz/tap/arc`
or `cargo install architect-arc --locked`.

## Quick start

```bash
arc login     # sign in with the browser, and get a key for this computer
arc claude    # start Claude Code on the exchange
arc           # open the menu
```

## Supported tools

`arc` starts these coding agents:

| Agent              | Command         | Agent         | Command          |
| ------------------ | --------------- | ------------- | ---------------- |
| Claude Code        | `arc claude`    | Goose         | `arc goose`      |
| Codex              | `arc codex`     | Crush         | `arc crush`      |
| OpenCode           | `arc opencode`  | Factory Droid | `arc droid`      |
| GitHub Copilot CLI | `arc copilot`   | FreeHand      | `arc freehand`   |
| Grok Build         | `arc grok`      | OpenHands CLI | `arc openhands`  |
| DeepSeek Harness   | `arc dsh`       | Hermes Agent  | `arc hermes`     |
| Pi                 | `arc pi`        | OpenClaw      | `arc openclaw`   |
| Oh My Pi           | `arc omp`       | Cline         | `arc cline`      |
| Qwen Code          | `arc qwen-code` | Mistral Vibe  | `arc mistral-vibe` |
| Kilo Code          | `arc kilo`      | Kimi Code     | `arc kimi-cli`   |
| Aider              | `arc aider`     |               |                  |

- **Apps.** `arc connect <tool>` shows the values to paste into Cursor, Roo
  Code, Open WebUI, Cherry Studio, n8n, ComfyUI and others.
- **Desktop apps.** `arc desktop <app>` writes the settings of Codex, Claude
  Desktop, Conductor, OpenCode, Zed or Herdr. See
  [Desktop apps](docs/guide.md#desktop-apps).
- **Libraries.** `arc exec -- <command>` runs your program with
  `OPENAI_BASE_URL`, `ANTHROPIC_BASE_URL` and the keys set. It suits the OpenAI,
  Anthropic and Vercel AI SDKs, LangChain, LiteLLM, LlamaIndex and others.

`arc tools` lists all of them.

## Everyday commands

```bash
arc claude opus/auto           # choose the main model and the subagent model
arc codex --cap 0.50           # at most 0.50 USD for each request
arc claude --worktree          # work in a new git worktree
arc model                      # list and pick models
arc workspace balance          # money left
arc job                        # read the receipt of a request
arc doctor                     # the settings in use, and what is wrong
```

`arc <command> --help` gives every flag. The [guide](docs/guide.md#commands)
lists every command.

## Keys and privacy

- A coding agent gets the key in its environment. `arc` keeps its settings in a
  file that only you can read. Some desktop apps need the key in a file of their
  own: see [Desktop apps](docs/guide.md#desktop-apps).
- `arc` sends an anonymous usage event when a command ends. It never sends a
  prompt, an argument, a file path or a key. `arc telemetry off` turns it off.
- `arc record` keeps your prompts on your computer, and only after you give
  consent. It uploads only what you review and publish.

The details are in [Keys and privacy](docs/guide.md#keys-and-privacy).

## Documentation

| Document                             | Content                                                       |
| ------------------------------------ | ------------------------------------------------------------- |
| [Guide](docs/guide.md)               | Commands, the menu, desktop apps, settings, keys and privacy. |
| [Architecture](docs/architecture.md) | Source layout and vocabulary.                                 |
| [Recipes](recipes/README.md)         | The format of the tool setups.                                |
| [Changelog](CHANGELOG.md)            | Changes in each release.                                      |
| [`AGENTS.md`](AGENTS.md)             | Rules for coding agents that change this repository.          |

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
