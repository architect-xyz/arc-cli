# AGENTS.md

Guidance for AI coding agents that work in this repository.

## Project

`arc` is the command-line tool for [Architect Inference](https://inference.ai.exchange),
an auction exchange for LLM inference. The root of the
workspace is the `arc` package, and `addons/` holds the add-ons. It starts coding
agents with the exchange as their provider, and it manages keys, balance and
settings.

[`docs/architecture.md`](docs/architecture.md) has the source layout and the
domain vocabulary. Use that vocabulary in code and text.

## These files are public

Architect publishes these files to the public repository
`architect-xyz/arc-cli`. Do not commit to that repository: each update replaces
its files.

- Do not commit a key, a token, a `.env` file or a real account value. Tests use
  made-up values such as `sk-architect-test`.
- Describe only what `arc` and the public API do. Do not add facts about the
  servers behind the API.
- Do not add a link that only Architect staff can open.

## Rules for the code

- `arc` writes no file that holds a key, except its own config file (mode
  `0600`) and the files that [the guide](docs/guide.md#desktop-apps) lists for
  desktop apps.
- A setup guide never holds the key. A plan for a terminal tool writes no file
  that belongs to the user.
- Money is never a floating-point sum. The exchange computes each charge.
- Model output and project files are untrusted. Ask before you run a command or
  select a workspace that a project file names.
- A user can run an old `arc` on a new project file or config file. Add a
  setting so that old files still load.
- Start log and error messages in lowercase.
- Import `anyhow!`, `bail!` and `anyhow::Result` at the top of a file.
- Add a comment only for a reason or a limit that the code does not show.
- Prefer inline `assert_eq!` values to new fixture files.

## Recipes

`recipes/` is also read by the connect guide on the Architect Inference web
site. A new key or a changed format needs a maintainer to agree. Read
[`recipes/README.md`](recipes/README.md) before you edit one.

## Workflow

1. Make a branch from `main`.
2. Make the change, with a test for each change in behavior.
3. Run `just format`, then `just check`.
4. Open a pull request. Write its title as a conventional commit, such as
   `feat(claude): add a flag`. The body has `## Summary` and `## Test plan`.

Write commit messages in the imperative, capitalized, with no trailing
punctuation. Write documentation and comments with the
[plain-language skill](.agents/skills/plain-language/SKILL.md).

## Skills

| Skill                                                    | Use it to                             |
| -------------------------------------------------------- | ------------------------------------- |
| [`add-harness`](.agents/skills/add-harness/SKILL.md)     | Add a coding agent that `arc` starts. |
| [`release`](.agents/skills/release/SKILL.md)             | Release a new version.                |
| [`plain-language`](.agents/skills/plain-language/SKILL.md) | Write documentation and comments.   |
