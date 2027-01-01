# Changelog

Every release of `arc` (named `liquid` in older releases), newest first. Add a
`## <version> -- <date>` section in the pull request that increases the version.
The release workflow uses that section as the release notes.

## 5.9.1 -- 2027-01-01

### Changed

- open an agent without a wait for the model list
- end each command without a 300 ms wait for the usage event
- give the terminal back sooner when an agent closes

### Fixed

- keep what the first run of an install saved
- count only the requests of the run in its receipt
- send the exact request cap
- end the session key when a run stops early
- accept a creator id in an allowlist
- let the arc-cli mirror follow the arc enable change


## 5.9.0 -- 2026-12-30

### Added

- read a job that has no fee
- add arc enable for add-ons that download on demand


## 5.8.0 -- 2026-12-23

### Added

- show an Architect header in arc claude sessions


## 5.7.0 -- 2026-12-21

### Added

- list the tool book with prices and a cap in OpenCode


## 5.6.0 -- 2026-12-18

### Added

- read the model list of the exchange in OpenCode 2


## 5.5.1 -- 2026-12-13

### Fixed

- keep a person's own keys away from the exchange


## 5.5.0 -- 2026-12-12

### Added

- add Qwen Code
- add Mistral Vibe
- add Kilo Code
- add Kimi Code
- add Aider


## 5.4.0 -- 2026-12-08

### Fixed

- name the right folder and command in user text: the project config is `.arc/config.toml` and the command is `arc`
- send `architect-*` user agents and read the `architect.` router prefix, as well as `liquid.`

### Changed

- build `arc` with no crate of the exchange, so it can be published on its own


## 5.3.0 -- 2026-12-07

### Added

- add FreeHand as a harness


## 5.2.0 -- 2026-12-06

### Fixed

- make the arc login key end with its approval


## 5.1.0 -- 2026-12-04

### Fixed

- name the models of arc claude in the Claude Code model picker


## 5.0.0 -- 2026-12-03

### Added

- refuse a model that the exchange does not provide

### Other

- group harness files by kind of client


## 4.22.0 -- 2026-12-02

### Added

- pick the model of arc claude in the order of Claude Code


## 4.21.0 -- 2026-12-02

### Fixed

- save a /model choice only when no arc start wrote it


## 4.20.0 -- 2026-12-01

### Fixed

- read an event stream answer in the MCP bridge


## 4.19.0 -- 2026-11-30

### Fixed

- declare the chosen model in the Oh My Pi profile
- start OpenCode 2 on a private server with the key of the run


## 4.18.0 -- 2026-11-27

### Added

- add arc desktop herdr and a Herdr guide

### Fixed

- declare image input for OpenCode models


## 4.17.0 -- 2026-11-26

### Added

- set up desktop apps with arc desktop

### Fixed

- stop setting LIQUID_API_KEY so OpenCode shows Architect Auto


## 4.16.0 -- 2026-11-26

### Fixed

- remove repository-level settings overrides


## 4.13.0 -- 2026-11-24

### Added

- add subagent and auto mode model settings


## 4.9.0 -- 2026-11-20

### Fixed

- print arc, not liquid, in the CLI messages


## 4.8.0 -- 2026-11-19

### Added

- draw the CLI in deep blue with the Architect mark


## 4.1.0 -- 2026-11-15

### Added

- point the kimi harness alias at kimi-k3.1-pro

### Fixed

- add the projects flag to liquid login


## 3.7.0 -- 2026-11-09

### Added

- give coding agents a session key, the origin and a liquid api command

### Other

- settle a worktree when it is dropped
- choose the workspace and key of a run in one function
- test how launch flags and the scope choice become a request
- share the resume request between the two menus
- show every setting through one function
- let each harness declare what it does with a launch
- read the model catalog once per launch and test the launch inputs


## 3.5.0 -- 2026-11-05

### Fixed

- pick the OpenCode model in the config and send a thinking budget as an effort level


## 3.4.0 -- 2026-11-05

### Added

- add liquid zdr and a picker for purchasing rules

### Other

- let a CLI token list and make projects in the access test


## 3.3.0 -- 2026-11-04

### Added

- add liquid project init with a key for the project
- style the record consent notice
- add liquid setup, a guided first run

### Other

- say Droid needs a Factory sign-in first


## 3.2.0 -- 2026-11-04

### Added

- ask for a provider when a model has several

### Fixed

- keep the model name readable on small screens


## 3.1.0 -- 2026-11-03

### Added

- record the prompts of a project with consent and review


## 3.0.0 -- 2026-11-03

### Added

- add worktrees, project config and doctor to liquid

### Fixed

- list every model in OpenCode, Crush and Grok Build and resume the latest session
- say that a router model may set its own first-token limit
- show the list price of a model on offers from the buyer's own cloud


## 2.14.0 -- 2026-11-02

### Added

- add Factory Droid as a harness with a guide and recipe
- add glm, argon, astra and qwen model aliases

### Fixed

- set the output limit and the window of a harness from the model
- send saved rules and ttft limit from Oh My Pi, Goose, Cline and OpenHands
- the TUI table follows the filter, read the byok tab of a models link, explain the login key


## 2.13.0 -- 2026-11-02

### Added

- edit filters in the TUI, show BYOK models and offers, fix BYOK names for Claude Code


## 2.12.0 -- 2026-11-01

### Added

- show eligible models first, add a Guardrails tab and a byok filter


## 2.11.1 -- 2026-11-01

### Other

- build the Apple Silicon binary on macos-15


## 2.11.0 -- 2026-10-31

### Added

- give liquid claude and liquid opencode sessions the Liquid MCP server


## 2.8.0 -- 2026-10-28

### Added

- take short model names and main/sub in liquid opencode
- switch between saved workspaces and show Organization › Workspace


## 2.6.0 -- 2026-10-26

### Fixed

- keep the Claude Code settings of liquid claude apart
- keep one API key for each workspace and check it before an agent starts

### Other

- show how to start Claude Code in auto mode


## 2.4.0 -- 2026-10-26

### Fixed

- remove the saved model with off, and refuse list as a model


## 1.34.0 -- 2026-10-22

### Added

- offer fixed choices for model filters


## 1.33.0 -- 2026-10-21

### Added

- add Crush as a harness with a guide and recipe


## 1.30.0 -- 2026-10-20

### Added

- list the exchange's models in the DeepSeek Harness patch
- add cache and uptime columns to the models table


## 1.27.0 -- 2026-10-19

### Added

- add DeepSeek Harness integration

### Performance

- speed up model, filter and tools, and fix picker escape codes


## 1.21.0 -- 2026-10-16

### Added

- add liquid mcp commands and RikkaHub and ComfyUI guides
- spinner, steps and release notes in liquid update
- list commands and integrations apart in the help
- sign in and create the key in one command
- add liquid update and a notice when a newer version exists
- pin the Claude Code main agent and route subagents through liquid.auto
- send ttft and rules from every harness, and name the rule in x-liquid-rules errors
- full-screen menu, resume row and session receipts
- animated banner and submenus in the liquid menu
- add workspace balance, workspace usage and job commands
- add model picker, filter wizard and config to liquid
- report anonymous usage events and show them to operators
- release command, Liquid CLI page and Markdown for agents
- add the liquid CLI: coding-agent launcher, API keys and browser login

### Fixed

- show liquid.auto in filtered model search and pick default model in TUI
- show a notice when the window is too small for the full-screen menu
- serve the login approval page at /cli/auth


## 1.18.0 -- 2026-10-15

### Added

- add liquid mcp commands and RikkaHub and ComfyUI guides


## 1.16.0 -- 2026-10-14

### Added

- spinner, steps and release notes in liquid update


## 1.14.0 -- 2026-10-14

### Fixed

- show liquid.auto in filtered model search and pick default model in TUI


## 1.13.0 -- 2026-10-14

### Added

- list commands and integrations apart in the help

### Fixed

- show a notice when the window is too small for the full-screen menu


## 1.12.0 -- 2026-10-14

### Added

- sign in and create the key in one command
- add liquid update and a notice when a newer version exists


## 1.11.0 -- 2026-10-13

### Added

- pin the Claude Code main agent and route subagents through liquid.auto


## 1.10.0 -- 2026-10-13

### Added

- send ttft and rules from every harness, and name the rule in x-liquid-rules errors


## 1.9.0 -- 2026-10-13

### Added

- full-screen menu, resume row and session receipts
- animated banner and submenus in the liquid menu


## 1.8.3 -- 2026-10-12

### Added

- add workspace balance, workspace usage and job commands
- add model picker, filter wizard and config to liquid

## 1.8.2 -- 2026-10-12

### Added

- filter the model list by query in the API, CLI and models page
- report anonymous usage events and show them to operators

## 1.8.1 -- 2026-10-12

### Fixed

- serve the login approval page at /cli/auth

## 1.8.0 -- 2026-10-12

### Fixed

- build the Intel macOS CLI on macos-15-intel

## 1.7.0 -- 2026-10-12

### Added

- add the liquid CLI: coding-agent launcher, API keys and browser login
- release command, Liquid CLI page and Markdown for agents
