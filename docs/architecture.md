# Architecture

## Source layout

```text
src/
  main.rs         starts the program and sends each command to its code
  cli.rs          every command, flag and argument, and the usage-event names
  addons.rs       `arc enable`, `arc disable` and the start of an add-on
  api/            the account gateway and the exchange: records and clients
  claude_home.rs  the Claude Code config directory of `arc claude`
  commands/       one file for each command group
  config/         the saved settings, and the environment applied on top
  harness/        one file for each tool: a setup guide and a plan to start it
    agents/         terminal coding agents
    apps/           desktop and web applications
    openai/, sdks/, vector_stores/   libraries and databases
    recipes.rs      reads recipes/
  launch.rs       starts a tool or a program and reads the receipt afterwards
  menu/           the menu: the banner, the classic list and the full screen
    tui/            app (state and keys), ui (drawing), data (loading)
  models/         the model list and its filters, name rules, picker and wizard
  options.rs      `arc config`: the settings for coding agents
  record/         the project link, the recording proxy, the queue and the review
  release.rs      downloads, checks and installs a release file
  session/        installed tools, the last session and the session receipt
  telemetry.rs    the anonymous usage event
  update.rs       `arc update`
recipes/          the setup of each tool, embedded at build time
tests/it/         tests that run the built `arc` against fake tools
scripts/          the installer
```

## How a launch works

1. `arc` reads the global settings, then the project file, then the environment
   and the flags.
2. The tool builds a **plan**: a program, its arguments and its variables.
3. `arc` starts the program with the key in that process only.
4. After the program stops, `arc` reads the receipts of the session and prints
   the charge.

## How an add-on works

An add-on is a program with the name `arc-<add-on>`. Its code is a package of its
own in `addons/<add-on>/`, with its own version. `src/addons.rs` holds the list of
the add-ons. `protocol` in the `Cargo.toml` of the package is the protocol that it
speaks.

`arc enable` reads `addons/<add-on>/latest.json` on the release site, which is
`INFERENCE_CLI_URL` or the default of the installer:

```json
{
  "version": "0.1.0",
  "protocol": 2,
  "assets": {
    "aarch64-apple-darwin": {
      "path": "addons/provider/v0.1.0/arc-provider-0.1.0-aarch64-apple-darwin.tar.gz",
      "sha256": "<the SHA-256 of the archive>"
    }
  }
}
```

A `path` starts at the release site. The archive is a `.tar.gz` file that
holds the program.

`protocol` is the version of the contract between `arc` and the add-on. `arc`
installs and starts only an add-on with its own protocol. In protocol 2, the
add-on gets its arguments unchanged and these variables:

| Variable                   | Value                                                        |
| -------------------------- | ------------------------------------------------------------ |
| `INFERENCE_ADDON_PROTOCOL` | `2`.                                                         |
| `ARCHITECT_BASE_URL`       | The address of the exchange.                                 |
| `INFERENCE_PROVIDER_TOKEN` | The token of `arc login --provider`. Not set before that sign-in. |
| `INFERENCE_ACCOUNT_URL`    | The address of the account gateway, if `arc` knows it.       |
| `INFERENCE_WORKSPACE`      | The workspace of the provider sign-in, if there is one.      |

`arc` removes `ARCHITECT_API_KEY` from the environment of an add-on. That key
buys inference, and no add-on needs it.

## Vocabulary

| Word        | Meaning                                                           |
| ----------- | ----------------------------------------------------------------- |
| exchange    | Architect Inference, which matches each request to an offer.       |
| provider    | A seller of inference.                                            |
| offer       | A standing price of a provider for a model.                       |
| cap         | The highest charge that the buyer allows for a request.           |
| receipt     | The record of what a settled request used and cost.               |
| workspace   | The account that holds the balance and the keys.                  |
| tool        | A program or library that `arc` can set up.                       |
| harness     | A terminal coding agent that `arc` starts.                        |
| add-on      | A program that `arc enable` downloads and `arc` starts by its name. |
| recipe      | The TOML file with the setup of one tool.                         |
