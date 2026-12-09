---
name: add-harness
description: Add a coding-agent harness to `arc` (a terminal agent that `arc <id>` starts) with its code, recipe, tests and docs. Use when you add support for a new tool.
---

# Add a harness

A harness is a terminal coding agent that `arc` starts: a `Tool` in
`src/harness/` with kind `Launch` or `LaunchAfterSetup`. Copy FreeHand
(`src/harness/agents/freehand.rs`) for a tool that reads flags.

## 0. Choose the id

Choose one kebab-case id, for example `freehand` or `factory-droid`. Use it for
the tool and the recipe. A Rust file name uses `_` in place of `-`.

## 1. Code

1. Add `src/harness/agents/<id>.rs` with `pub static TOOL: Tool`. Set `id`,
   `name`, `aliases`, `kind`, `dialect`, `program`, `caps`, `plan` and `guide`.
   Set `caps.resume` to the arguments that open the last session, or leave it
   `None`.
2. Declare the module in `src/harness/agents/mod.rs`.
3. Add `&agents::<id>::TOOL` to `all()` in `src/harness/mod.rs`. The order of
   that list is the order of `arc tools`.

The plan must point the tool at the exchange for one session only. It must not
write a file of the user. The guide must not hold the key.

## 2. Recipe

1. Add `recipes/<id>.toml`. Name the package in `install`, and no release.
2. Add the file to `FILES` in `src/harness/recipes.rs`.
3. Add the tool to "Supported tools" in `README.md`.

## 3. Tests

1. In the new module, test the arguments and variables of the plan. Test that
   the guide does not hold the key.
2. If the tool has `caps.resume`, add a row to
   `a_resume_option_reaches_each_tool_that_has_one` in `tests/it/launch.rs`.
3. Add a row to `no_other_tool_reads_the_model_settings_of_claude_code` in
   `tests/it/model_order.rs`.

## 4. Check

```bash
just check
```

Then start the real tool and send one request:

```bash
just run <id> --cap 0.10
```

This request spends from your balance. Ask the person before you run it.

## 5. Pull request

Tell the reviewer that the tool is new. A maintainer adds it to the connect
guide on the web site.
