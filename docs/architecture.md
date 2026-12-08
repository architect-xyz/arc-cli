# Architecture

## Source layout

```text
src/
  main.rs         starts the program and sends each command to its code
  cli.rs          every command, flag and argument, and the usage-event names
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
| recipe      | The TOML file with the setup of one tool.                         |
