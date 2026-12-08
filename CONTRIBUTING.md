# Contribute

Open an issue to report a bug or to ask for a change. Open a pull request
against `main`.

1. Make the change, with a test for each change in behavior.
2. Run `just format`, then `just check`. `just format` needs the nightly
   rustfmt: `rustup toolchain install nightly --component rustfmt`.
3. Write the pull request title as a conventional commit, such as
   `feat(claude): add a flag`.

[`AGENTS.md`](AGENTS.md) has the rules for the code. They apply to people and to
coding agents. To add a tool, follow
[the add-harness steps](.agents/skills/add-harness/SKILL.md).

Maintainers release with [the release steps](.agents/skills/release/SKILL.md).
