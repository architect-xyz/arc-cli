# Contribute

Open an issue to report a bug or to ask for a change.

The repository `architect-xyz/arc-cli` is a copy that Architect publishes. Each
update replaces its files, so a pull request cannot merge there. To propose a
change, link your branch in an issue. A maintainer applies the change at the
source.

1. Make the change, with a test for each change in behavior.
2. Run `just format`, then `just check`. `just format` needs the nightly
   rustfmt: `rustup toolchain install nightly --component rustfmt`.
3. Push the branch to your fork and link it in the issue.

[`AGENTS.md`](AGENTS.md) has the rules for the code. They apply to people and to
coding agents. To add a tool, follow
[the add-harness steps](.agents/skills/add-harness/SKILL.md).

Maintainers release with [the release steps](.agents/skills/release/SKILL.md).
