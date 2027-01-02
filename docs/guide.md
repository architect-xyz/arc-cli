# Arc CLI guide

## Install

```bash
curl -fsSL https://inference.ai.exchange/cli/install.sh | bash
```

The installer supports macOS and Linux, on Intel and Arm. It checks the
checksum of the download and puts `arc` in `~/.local/bin`. Two settings
change that: `INFERENCE_INSTALL_DIR` is the directory for the binary, and
`INFERENCE_CLI_VERSION` is a version to install in place of the newest one.

`arc update` replaces `arc` with the newest version. Other commands check
for a newer version once a day and print one line if there is one. The check
is off when stderr is not a terminal, `CI` is set or `INFERENCE_NO_UPDATE_CHECK=1`.

To build from source, see [the README](../README.md#build-from-source).

## Quick start

```bash
arc login     # sign in; also makes a key for coding agents and saves it
arc claude    # start Claude Code: Opus main agent, architect.auto subagents
arc           # open the menu
```

If you already have a key, run `arc login --key sk-architect-...` in place of
the first command.

`arc claude` keeps the Claude Code settings, history and `/model` choice of
its sessions in `~/.config/arc/claude` (an older `~/.config/liquid/claude` stays in use while it is the only one), so a plain `claude` keeps its own.
The header of a session shows the `>_` mark, the main model and the subagent
model. An older Claude Code, such as 2.1.303, shows its own logo. An announcement
of the exchange can show under the header. The daily check for a newer version
reads it, so `INFERENCE_NO_UPDATE_CHECK=1` stops new ones. Run `/dismiss` in the
session to hide an announcement for good. The next announcement still shows.
The first start asks which parts of `~/.claude` to share.
`arc config claude-share` changes the answer. `arc model --subagent <model>`
saves the subagent model, and `arc model --auto-mode <model>` saves the model
that checks actions in Claude Code's auto mode. Each session also has the MCP
server of the exchange with the saved key, so Claude can buy images, speech and
video.

### Your own keys stay out of the session

A tool can find a key of your own and send it to the exchange next to the key
of `arc`. `arc` empties each variable that a tool reads such a key from:
`ANTHROPIC_API_KEY` for Claude Code, and `COPILOT_PROVIDER_BEARER_TOKEN` and
`COPILOT_PROVIDER_API_KEY_COMMAND` for the GitHub Copilot CLI. A tool does not
start when a file gives it a key that `arc` cannot replace. With `--worktree`,
`arc` checks the current folder and the new worktree:

- `arc claude`, when `claude auth status` shows an `apiKeySource`: an
  `apiKeyHelper` setting, or a login with an Anthropic API key in
  `~/.config/arc/claude`. The error names the file that sets `apiKeyHelper`.
  - If that file is the `settings.json` of a plain `claude`, run
    `arc config claude-share` and leave out `settings`. Do not remove the
    setting: the plain `claude` needs it.
  - If no file that `arc` reads sets it, settings that your organization
    manages can set it. `arc claude` cannot replace them.
  - For a login, run `CLAUDE_CONFIG_DIR=~/.config/arc/claude claude auth logout`.
    This does not sign out a plain `claude`.
- `arc claude`, when a `.claude/settings.json` or `.claude/settings.local.json`
  file sets `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_BASE_URL` or
  `ANTHROPIC_CUSTOM_HEADERS` in `env`.
- `arc aider`, when a `.env` file that Aider loads sets `AIDER_OPENAI_API_KEY`
  or `AIDER_OPENAI_API_BASE`. A `.env` file with `OPENAI_API_KEY` is fine.

## The menu

`arc` with no command opens a menu. It has two forms:

- **Full screen.** A list of sections on the left and the section on the right.
  Press `1` to `5` or Tab to change section, `/` or Ctrl-K to search, and Esc to
  go back.
- **Classic.** One list after another, in the scrollback of your terminal. It
  works over a slow link and in a small window.

`arc` opens the full-screen form when the terminal has at least 80 columns
and 24 rows. Choose the form with a flag, a setting or an environment variable:

```bash
arc --classic              # the list, for this run
arc --tui                  # the full screen, for this run
arc config ui classic      # the list, every time
arc config ui auto         # decide from the size of the terminal
INFERENCE_UI=tui arc          # one shell
```

Both forms offer the same things: resume your last session, start a tool,
search models and apply filters, read the balance and usage, manage keys, and
change settings. Where a choice has a short list of values, you pick from the
list and do not type. Without a terminal, `arc` prints your settings and
exits.

## Commands

| Command                                            | What it does                                                     |
| -------------------------------------------------- | ---------------------------------------------------------------- |
| `arc claude`, `codex`, `opencode`, `run <tool>` | Start a coding agent on the exchange.                            |
| `arc <tool>`                                    | The same, for every terminal tool in `arc tools`.             |
| `arc tools`, `arc connect <tool>`            | List the tools. Show the setup for an app or SDK.                |
| `arc desktop codex`, `conductor`, `claude`, `opencode`, `zed`, `herdr` | Set up a desktop app to use the exchange. See [Desktop apps](#desktop-apps). `--print` shows the change only. `arc desktop remove <app>` undoes it. |
| `arc mcp claude`, `codex`, `cursor`, `opencode`  | Connect the agent to the MCP server of the exchange in one step. `--stdio` uses the saved key instead of the browser sign-in. `--print` shows the change only. |
| `arc mcp`, `mcp remove <agent>`, `mcp url`      | Show which agents are connected. Remove the server from an agent. Print its address. |
| `arc exec -- <command>`                         | Run any program with `OPENAI_BASE_URL` and the like set.         |
| `arc api <METHOD> <path>`                       | Send one request to the exchange with the key and the origin added. |
| `arc setup`                                     | Guided first run: sign in, pick the default agent, ranking and cap, connect MCP, save the project file. Needs a terminal. |
| `arc login`, `logout`                           | Sign in with the browser, with a key for this computer. Remove both. |
| `arc login --provider`                          | Sign in to answer reservations for a provider and to manage it. See [Provider sign-in](#provider-sign-in). |
| `arc keys list`, `create`, `revoke`             | Manage API keys. Needs `arc login --keys`.                    |
| `arc workspace balance`, `usage`                | Read the money of the workspace. Needs `arc login`.           |
| `arc job [id]`                                  | Pick a settled job and read its receipt.                         |
| `arc model`, `model apply`, `model open`        | List and pick models. Narrow the list that agents see.           |
| `arc collections`, `collections show <name>`    | List the sets of models that you call by one name, such as `collection:deepseek`. No sign-in needed. |
| `arc presets`, `presets show <name>`            | List the saved presets of the workspace and the name to send, `preset:<name>`. Needs `arc login`. |
| `arc config`, `arc cap`                      | Ranking, reasoning effort, first-token limit, window, cap, menu. |
| `arc init`                                      | Save the settings that apply now to `.arc/config.toml` in this folder. `--print` shows the file only. `--check` checks the values in it. |
| `arc doctor`                                    | Show the settings in use here, the files they come from, and what is wrong. `--json` for scripts. |
| `arc worktree`, `worktree rm <name>`, `worktree prune` | List the worktrees that `--worktree` made (`--json` for scripts). Remove one. Remove the ones with no changes (`--dry-run` shows them first). |
| `arc project init [name]`                       | Set this folder up for a project in the terminal. It lists or makes the project, makes an API key for it with a spend limit, expiry and preset, saves the key for this project on this computer, asks about recording, and saves `.arc/config.toml`. The browser opens only to sign in, because the token needs the `projects` and `keys` rights. The file holds no secret, so commit it. Run it in a clone to finish the setup on another computer. |
| `arc project link <slug>`, `unlink`, `show`     | Link this folder to a project of the exchange. Each tool run here sends the cost tag of the project, so its calls count toward it. `--project <slug>` does the same for one run. |
| `arc record --prompts`, `record status`, `record review`, `record publish`, `record off`, `record forget` | Record the prompts of a project on this computer. See [Recording prompts](#recording-prompts). |
| `arc trust`                                     | Allow what this project's `.arc/config.toml` asks for: a setup command, a pinned workspace. `--revoke` takes it back. |
| `arc telemetry`                                 | Turn the anonymous usage events on or off.                       |
| `arc enable [add-on]`, `disable <add-on>`       | Download an add-on, or remove it. With no name, list the add-ons. See [Add-ons](#add-ons). |
| `arc update`                                    | Replace `arc` and its add-ons with the newest versions.          |

Run `arc --help` or `arc <command> --help` for every flag. Any argument
that `arc` does not use goes to the agent unchanged:

```bash
arc claude --model architect/auto -p "explain this repository"
arc codex --cap 0.50 exec "say ready"
arc claude --yolo --worktree "" -p "fix the build"
```

To run a tool in its own git worktree, add `--worktree` before the model. `arc`
makes the worktree under `.arc/worktrees/` on the branch `arc/<name>`. A worktree that an older version made under `.liquid/worktrees/` stays listed and removable, starts
the tool in the same subfolder of it, and removes it when the run changes
nothing. The command fails when the current folder is not in a git repository.

| Flag               | Effect                                                              |
| ------------------ | ------------------------------------------------------------------- |
| `--worktree=name`  | Set the name. If a worktree of that name exists, `arc` uses it again and never removes it. |
| `--base <ref>`     | Start from a branch or commit. The default is `HEAD`.               |
| `--keep`           | Keep the worktree of a run that changed nothing. `--no-keep` undoes a saved `keep`. |
| `--no-worktree`    | Run in the current folder though the project settings turn worktrees on. |

`arc` reads these flags only before the model and before any flag that it
does not know, as it does for `--model` and `--cap`. After that point the tool
gets everything, including Claude Code's own `--worktree` flag, and `arc`
prints a note. To use the worktree of Claude Code, put `--` first. When a run
leaves commits and `gh` is installed, `arc` offers to push the branch and
open a pull request.

```bash
arc claude --worktree opus/auto
arc omp --worktree=try-parser --base main
arc worktree          # list, with the state of each
arc worktree prune    # remove the ones with no changes
```

`arc` reads its own flags (`--model`, `--cap`, `--filter`) before the first
flag that it does not know. Everything after that goes to the agent. To pass a
flag that `arc` owns, put `--` first: `arc claude -- --model sonnet`.
`arc` prints a note when you pass a flag that it already sets for the agent,
such as `--mcp-config` for Claude Code, because your copy may override the
exchange setup.

When a tool that `arc` started ends, `arc` prints what the exchange
settled during the session: the requests, the charge, and the largest charge
against your cap. It does this at a terminal only. The receipt counts the
requests of the session key of that run. When the run uses the saved key, the
receipt counts every request of the workspace in that time.

An agent can ask for a reasoning level that an offer does not take. `arc` lets
the exchange use another level, or no level, for each agent except OpenClaw. The
receipt shows the asked level and the sent level. To accept only the asked level,
run `arc config rules reasoning_fallback=exact`. For an agent with a setup of its
own, such as Pi or Hermes Agent, run the setup of `arc connect <tool>` again
after you change the rule. The setup of FreeHand keeps the value that is in
`~/.freehand/config.json`, so change `reasoning_fallback` in that file.

## Add-ons

An add-on is a separate program with its own command. `arc` does not include
it, so `arc` stays small. The only add-on is `provider`.

```bash
arc enable             # list the add-ons and their versions
arc enable provider    # download the add-on
arc provider --help    # run it
arc disable provider   # remove it
```

- `arc` downloads an add-on only when you run `arc enable`. A project file
  cannot enable one. If an add-on has no release yet, `arc enable` says so.
- `arc` checks the SHA-256 checksum of the download before it installs the add-on.
- The files are in `$XDG_DATA_HOME/arc/addons/`, or in
  `~/.local/share/arc/addons/`. `arc` starts an add-on only from there, and
  never from `PATH`.
- Each argument after the name goes to the add-on unchanged. Put a flag of
  `arc` before the name: `arc --workspace acme provider`.
- The add-on gets the sign-in of `arc login --provider` in its environment only.
  It never gets your API key.
- `arc update` also updates the add-ons that you enabled.

## Desktop apps

A desktop app does not get the environment of your shell, so `arc claude` and
`arc codex` cannot reach it. `arc desktop <app>` writes the settings file of
the app. It uses the saved model, cap, filter and rules, as `arc <tool>` does.
Quit and reopen the app after a change.

| App                | Command                 | What it writes                                                                                                         |
| ------------------ | ----------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| Codex              | `arc desktop codex`     | The `architect` provider in `~/.codex/config.toml`. The Codex app, the IDE extension and the `codex` CLI read it.         |
| Conductor          | `arc desktop conductor` | `~/.config/arc/conductor.env`, with the variables of `arc claude`, and its path in `~/.conductor/settings.toml`.          |
| Claude Desktop     | `arc desktop claude`    | `~/.config/arc/claude-desktop.json`. Load it in Developer → Configure Third-Party Inference… → Import configuration….     |
| OpenCode           | `arc desktop opencode`  | The `architect` provider and the models of `arc opencode` in `~/.config/opencode/opencode.json`. The OpenCode app and the `opencode` CLI read it. |
| Zed                | `arc desktop zed`       | The variables of `arc claude` on the Claude Agent (`agent_servers.claude-acp.env`) in `~/.config/zed/settings.json`.      |
| Herdr              | `arc desktop herdr`     | An `arc-<tool>` entry in `~/.config/herdr-app/programs.json` for each installed agent, which runs `arc <tool>` from Herdr's agent menu. |

Codex and Claude Desktop run `arc desktop key` to get the key, so their files
hold no key. OpenCode reads the key from `~/.config/arc/opencode.key`, and
Conductor from `conductor.env`. Only their owner can read these two files.
Zed gives an agent only the variables in its settings, so Zed's
`settings.json` holds the key. Do not share or commit that file. The JSON
files can hold comments, and `arc` keeps them. Before the first change to a settings file of
an app, `arc` saves a copy next to it with the extension `.arc-backup`.
`arc desktop remove codex` and `arc desktop remove opencode` restore the model
and the provider from that copy. Herdr's file holds no key: each entry runs
`arc`, which reads the saved key, model and cap at each start.
`arc desktop remove herdr` takes out only the `arc-<tool>` entries that run `arc`.

Claude Desktop with the imported file runs in its third-party mode, apart
from your claude.ai account. To go back, choose the Anthropic sign-in on the
sign-in screen.

## Configuration

`arc` keeps its settings in `~/.config/arc/config.toml`, readable by its
owner only. The first run copies `~/.config/liquid/config.toml` there, and
leaves the old file. A project folder `.liquid` of an older version still
works, and `.arc` wins when a folder has both. The environment variables moved
from the prefix `LIQUID_` to `INFERENCE_`. The old names still work, and
`arc` does not change `ARCHITECT_API_KEY` and `ARCHITECT_BASE_URL`. These environment variables win over the file:

| Variable              | Effect                                                        |
| --------------------- | ------------------------------------------------------------- |
| `ARCHITECT_API_KEY`      | The key that coding agents spend with.                        |
| `ARCHITECT_BASE_URL`     | The router. The default is the production exchange.           |
| `INFERENCE_ACCOUNT_URL`  | The account gateway, when it is not `gateway.<domain>`.       |
| `INFERENCE_APP_URL`      | The web application, when it is not the domain of the router. |
| `INFERENCE_CLI_CONFIG`   | The path of the config file. `INFERENCE_CONFIG` still works and prints a note, because the server programs use that name for their own `inference.toml`. |
| `INFERENCE_UI`           | `tui` or `classic`.                                           |
| `INFERENCE_ANNOUNCEMENTS_FILE` | A local JSON file to show in place of the announcement of the site, for a test. Each `arc claude` start reads it. |
| `INFERENCE_NO_ANIMATION` | Set it to skip the wave of the banner.                        |
| `INFERENCE_TELEMETRY`    | `off` turns the usage events off.                             |
| `DO_NOT_TRACK`        | Any value turns the usage events off.                         |

To point `arc` at a local exchange, set `ARCHITECT_BASE_URL`.

### Settings for one project

`arc init` saves the models, ranking, effort, cap, filter, first-token
limit, rules, window and model aliases that apply now to `.arc/config.toml`
in the current folder. The models are the primary, subagent and auto mode
models. A version of `arc` from before the subagent and auto mode models
cannot read a file that sets them. The file holds no key and no token, so you can commit it.
In that folder and the folders below it, `arc` reads the file over the global
settings, and `arc config`, `arc model` and `arc cap` save to it. Keys,
tokens, the router and the other settings stay in the global file.

| Flag       | Effect                                                                 |
| ---------- | ---------------------------------------------------------------------- |
| `--local`  | Use the project file, and make it in this folder if there is none.     |
| `--global` | Ignore the project file for this command, and read and save globally.  |

```bash
arc init
arc config rank economy          # saved to .arc/config.toml
arc --global config rank fastest # saved to ~/.config/arc/config.toml
arc config --sources             # each setting, and the file it comes from
```

`INFERENCE_SCOPE=local` or `global` works as the flag does. Besides the settings
above, the project file can hold these keys:

```toml
tool = "omp"            # bare `arc` starts this tool; also `arc config tool omp`
workspace = "acme"      # runs here spend from this signed-in workspace

[worktree]
enabled = true          # every run uses a worktree
base = "main"
copy = [".env"]         # ignored files to copy into a new worktree
setup = "npm ci"        # runs in a new worktree before the tool starts
keep = false
```

You can set the `[worktree]` keys with `arc config`, such as
`arc config worktree.copy .env,.env.local` and `arc config worktree.setup 'npm ci'`.
`arc init --check` checks every value of the file, and `arc doctor` shows
the whole picture. Each command that saves says which file it wrote.

A project file comes with a repository, so its `setup` command and its
`workspace` are choices of someone else: one runs code, the other picks which
workspace pays. `arc` asks before it uses either, and records the hash of
the file. A change to the file asks again. A setup command that you set
yourself with `arc config` is allowed at once. Without a terminal, run
`arc trust` after you read the file. When a run spends from a pinned
workspace, `arc` names the workspace before the tool starts. The
`workspace` key is applied in memory only. A command that changes the sign-in, such as `arc login`, refuses
to run there until you add `--global`.

## Provider sign-in

`arc login` is for a person who buys inference. `arc login --provider` is for a
person who answers reservations for a provider and manages it. Both open the browser, and you
can use one or both, in any order.

```bash
arc login               # buy: a sign-in, and a key for coding agents
arc login --provider    # sell: a sign-in for the providers of a workspace
```

- Pick the workspace that owns the provider. You must be an owner or admin of it.
- `arc` keeps this sign-in apart. Your other sign-in, your keys and the active
  workspace do not change, and no coding agent uses it.
- `arc` keeps one provider sign-in. A new one replaces it.
- A sign-in from `arc` 5.9 or older can answer reservations only. Run
  `arc login --provider` again to manage deployments, listings and prices.
- `arc whoami` shows both. `arc logout` removes both, and `arc logout
  <workspace>` removes the ones of that workspace.
- To use a local stack, set `INFERENCE_ACCOUNT_URL` and `INFERENCE_APP_URL`.
  `--base-url` changes the exchange of your other sign-in, so it does not work
  with `--provider`.

## Provider commands

`arc provider` answers the reservation requests of a provider. Enable the add-on
and sign in first:

```bash
arc enable provider
arc login --provider
arc provider requests                                      # the open requests
arc provider request 3f2a                                  # one request and its terms
arc provider quote 3f2a --input 0.10 --output 0.40         # offer prices
arc provider decline 3f2a -m "No capacity in March"
arc provider messages 3f2a                                 # read the conversation
arc provider reply 3f2a "We can start on the 1st"
arc provider revisions 3f2a                                # each revision of your quote
arc provider contracts
```

Manage the provider with these commands:

```bash
arc provider deployments
arc provider link 7c1d my-deployment       # serve a contract with a deployment
arc provider listings                      # the open listings
arc provider listings post --deployment my-deployment \
  --input 0.10 --output 0.40 --cache-read 0.01 \
  --uptime 99.9 --requests-per-day 100000 \
  --size spend=100,rpd=2000,rpm=300,months=3
arc provider listings close 9e0b
arc provider bulk-prices set gpt-oss-120b --input 0.10 --output 0.40
arc provider bulk-prices remove gpt-oss-120b
arc provider pause                         # disconnect the agent, remove its offers
arc provider resume
```

- Name a request by its id, or by the start of it.
- A price is in USD for 1M tokens, with at most 9 decimal places.
- A quote offers the terms that the buyer asked for. The buyer can accept it at
  once, so `arc` asks before it sends one. Add `--yes` to send without a question.
- To offer other terms, run `quote` with `--dry-run` and save the JSON. Change it,
  then send it with `--file`. Use a file also for a request that is not for tokens.
- If the workspace has more than one provider, add `--provider <handle>` or set
  `INFERENCE_PROVIDER`. `arc provider list` shows the handles.
- A buyer can buy a size of a listing at once, with no quote. Give `--size` one
  time for each size: the USD of each month, the requests of each day, the requests of each
  minute and the months. `tpm` sets the tokens of each minute.
- A bulk price is a guide and not an offer. Leave out the prices of `set` to list
  a model with no price.
- `--json` prints the answer of the exchange, for a script.
- The schedule signature, payouts, provider keys and access are in the web
  application only.

## Project keys

A folder that is linked to a project spends with the key that
`arc project init` saved for the project, in place of the active key.
`ARCHITECT_API_KEY` and `--workspace` still win, and a folder with no saved key
for its project keeps the active key. The key is in the global file only, never
in `.arc/config.toml`, and `arc logout` of its workspace removes it. A
second computer makes its own key when you run `arc project init` there.

## Recording prompts

A project of the exchange can show the prompts that built it. `arc record`
collects them on your computer. It uploads a prompt only after you review it and
run `arc record publish`. The `record = true` key
of `.arc/config.toml`, which `arc project init` can set, says that the
project means to record. It is not consent. The first tool run on a computer
shows the notice and asks for a typed `yes`, and a no asks again on the next
run until the file says `record = false`.

```bash
arc project init               # one run: workspace, project, key, recording, config
arc project link corelight     # or only the link, once for each folder
arc record --prompts           # read the notice, then type yes
arc claude                     # your prompts queue here while it runs
arc record review              # keep, drop, redact or mark each prompt public
arc record off                 # stop recording; arc record forget deletes the queue
```

- Only a person at a terminal can turn recording on or review the prompts. A
  script or a coding agent cannot.
- While recording is on, the tool sends its calls to a proxy on a loopback
  port. The proxy passes each call to the exchange unchanged. It copies only the
  text that you typed. It never copies answers, tool output, files, system
  prompts or keys. It also counts the requests and the tool results of each
  prompt, and the seconds between the first and the last request, and it keeps
  only the numbers. If the proxy fails, the call still goes through.
- The scan flags text that looks like a secret. Such a prompt waits until you
  redact it or confirm it.
- `arc record publish` sends the prompts that you kept and the settings of
  the folder, after you read the list and type yes. The exchange stores each
  prompt encrypted. A prompt is private unless you pressed `p` for it in the
  review, and a public prompt shows on the page only when the project is on
  show. You can delete any prompt on the project page. Settings: it reads the
  project file, removes `workspace`, `exchange_project`,
  `worktree.setup` and `worktree.copy`, shows you the rest, and sends it only
  after you type yes. The page of the project shows it with a Copy button. It
  needs a person at a terminal and a token with the `projects` scope
  (`arc login --projects`). The exchange refuses the text if it holds a key or a
  token. The exchange refuses a change while the project is under review. A change to
  a project on show sends it back to review.
  `arc record publish --clear` removes what the page shows.
- `--no-record` turns the proxy off for one run. The queue is in
  `record/<project>/` next to the config file, readable by you only.

## Keys and privacy

- A coding agent receives the key in its environment only. `arc` writes no
  file that holds a key, except its own config file, which has mode `0600`.
- A browser sign-in gives a CLI token. The person who approves chooses its
  lifetime in the browser, and the exchange caps it by scope. The token can
  manage the workspace, and it cannot place jobs. An API key can place jobs,
  and it cannot manage the workspace.
- When a command ends, `arc` sends one anonymous usage event: the command
  name, the id of a known tool, the version, your operating system, whether it
  succeeded, and a random install id. It never sends a prompt, an argument, a
  file path, a model name, a key or a token. The first run sends nothing and
  prints a notice. `arc telemetry off` turns the events off. A second `arc`
  process sends the event, so the command does not wait for it. That process
  ends after 10 seconds or less.
- `arc record` is separate from the usage event. It keeps your prompts on
  this computer, and only after you give consent for a project.
