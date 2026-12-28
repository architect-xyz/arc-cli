# Harness recipes

One TOML file for each tool that `arc` knows. A recipe holds the install
command, the environment variables, the configure script and the code samples
that set up the tool for Architect Inference. `arc` embeds these files at build
time. A new file needs a line in `FILES` in
[`src/harness/recipes.rs`](../src/harness/recipes.rs).

The connect guide on the web site reads the same files. A new key or a changed
format needs a maintainer to agree.

## Keys

| Key             | Content                                                                    |
| --------------- | -------------------------------------------------------------------------- |
| `install`       | The install text of the guide. It names the package and no release.        |
| `[cli] install` | The one command that `arc` runs. Add it when `install` names more than one way. |
| `[env.vars]`    | The variables that the tool reads.                                         |
| `configure`     | A script that writes the settings of the tool.                             |
| `[[code]]`      | One sample for each language, with a `label`, a `language` and `content`.  |

The order of the keys in `[env.vars]` is the order of the guide, so do not sort
them. `$ARCHITECT_API_KEY` is the reference to the key. Never write a real key.

Some clients read their endpoint and more than one credential from the
environment, and send each credential that they find. `CLIENTS` in
[`src/harness/clients.rs`](../src/harness/clients.rs) lists them. A recipe that
sets the endpoint of one gives each of its credential variables a value: the
key, or `""`. Otherwise the person's own credential reaches the exchange, and
the build of `arc` fails.

## Tokens

| Token                                  | Value                                                                     |
| -------------------------------------- | ------------------------------------------------------------------------- |
| `{{origin}}`, `{{model}}`              | The exchange origin, without `/v1`, and the chosen model.                 |
| `{{models}}`                           | A JSON object of the model names, for a tool with no model list.          |
| `{{context_limit}}`, `{{output_limit}}` | The input window and the output limit of the model.                      |
| `{{keys_hint}}`                        | The text that sends a person to the page that makes keys.                 |
| `{{cap_usd:0.50}}`                     | The cap of a request. The text after `:` is the default.                  |
| `{{reasoning_fallback:any}}`           | What to accept when an offer does not take the asked reasoning level.     |
| `{{env_python}}`, `{{env_typescript}}` | One line for each variable of `[env.vars]`, with the indent of the token. |

A token with no value and no default is an error.
