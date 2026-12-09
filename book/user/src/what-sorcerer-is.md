# What sorcerer is

Sorcerer is a suite of small tools that read your code alongside you.

| tool | what it does |
|---|---|
| **scry** | reads what you just changed, researches it against the codebase and your rules, and puts the few things worth acting on in the margin |
| **conjure** | writes one small change where you ask |
| **spellbook** | conventions as data: generators that write a convention's files with holes to fill (now); rules and `spellbook check` (now); owned regions, fixes and packs (later) |
| **lackey** | a coding agent whose whole interface is your editor: no chat, it answers and works where you write (the newest; it runs Claude Code on your own subscription) |

Each tool is its own binary and its own language server. They never call each other: they
share one core library and compose through files in your project's `.sorcerer/`
directory.

```
.sorcerer/
  config.toml      one config file for every tool (committed)
  scry.toml        scry's steering: context, includes and rules (committed)
  languages/       your project's language files (committed)
  state/           what the tools remember (not committed)
```

You do not need a `.sorcerer/` directory to start. In a git repository with none, the
tools use their defaults.

## Two keys, no config

Out of the box, sorcerer needs two things:

- **A model.** If the `claude` command (Claude Code) is on your PATH, sorcerer uses it,
  on your subscription. Otherwise it uses Anthropic's API when `ANTHROPIC_API_KEY` is set.
  `[model] provider = "…"` in `.sorcerer/config.toml` overrides the choice.
- **Jev.** `JEV_API_KEY`, from a free sign-up at typesafe.ai. Jev answers the yes-or-no
  questions that keep the margin quiet (is this a nitpick, are these two findings the
  same) with calibrated probabilities, for a fraction of a cent.

Each tool's `doctor` command prints what it chose and why.

## Other providers

Any OpenAI-compatible server works as a provider. For a local Ollama:

```toml
# .sorcerer/config.toml
[model]
provider = "local"

[model.providers.local]
kind = "openai-compatible"
url = "http://localhost:11434/v1"
# which model each name the tools ask for means here
aliases = { sonnet = "qwen3:32b", haiku = "qwen3:8b" }
```

Set `OPENAI_API_KEY` when the server needs a key, and add `prices = { sonnet = [0.5,
1.5] }` (dollars per million input and output tokens) if you want its spend counted.

## Privacy and data

Your code stays on your machine except where this section says it goes. Sorcerer's own code calls three
kinds of place on the network, and no others. This list comes from the code in this repository:
every address the tools and the VS Code extension reach.

**1. The model you chose.** What goes there is your code: the changed units and their diff, your
rules, and whatever files the model reads to check a claim.

- With `claude` on your PATH (the default), sorcerer starts Claude Code in your project and
  Claude Code talks to Anthropic on your login.
- With `ANTHROPIC_API_KEY`, sorcerer calls Anthropic's API (`https://api.anthropic.com`, or the
  `url` set under `[model.providers.anthropic]`).
- With an `openai-compatible` provider, sorcerer calls the `url` in the config, such as a local Ollama.
  That keeps this part on your machine, but not the next.
- Lackey's tasks run Claude Code as an agent that may search the web and fetch web pages
  (WebSearch, WebFetch) without asking, and run a command you approve; what those send is the
  agent's choice and can quote your code. Scry and conjure turn both web tools off.

A project's own `.sorcerer/config.toml` can set a provider's `url` or `runner`. The editor asks
you to [trust](scry.md#trust) such a project first; **the command line does not**: running a tool
in a repository is consent. Read a cloned project's `.sorcerer/config.toml` before you run scry,
conjure or lackey in it.

A model never reads `.env` files (templates such as `.env.example` excepted), `.sorcerer/state/`,
`.git/`, anything outside the project, or your `not_evidence` paths
([What a model never reads](configuration.md#what-a-model-never-reads)). Keep secrets out of the
project's files all the same: Claude Code cannot be told to refuse every path outside the project.

**2. Jev, at `https://api.typesafe.ai`.** Jev is a hosted service by Typesafe that answers
sorcerer's yes-or-no questions. Each call sends your `JEV_API_KEY` and a request holding short
texts, not your repository:

- **scry** sends, for each finding, its issue type, its statement, its file and line, the code it
  cites and your project's rules (the rule it cites, or all of them). To tell whether two findings
  are the same problem it sends both and the code each is in. To check a claim it sends the
  claim, the checker's verdict and reason, and the code the checker cited.
- **conjure** sends something only when its writer was asked again to keep a spellbook rule and
  the second answer dropped code: the step's goal, the rules, both diffs and the dropped code.
- **lackey** sends what you write in a comment or instruction, where it is, **the whole file it
  is in**, the section it sits under and the session's changes; and, to place an answer or sort
  a final text, that text and the earlier instruction it may continue.
- **spellbook** sends Jev nothing: it calls no model.

Jev is required, not optional: scry does not run without a key, so **there is no offline
path** for scry.

What Typesafe does with what Jev is sent is set by Typesafe's own terms, not by this project.
Read them at [typesafe.ai](https://typesafe.ai) before you send Jev code you may not share.
<!-- OWNER: confirm what typesafe.ai keeps of Jev input -->

**3. GitHub.** Grammar libraries, the programs and git sources:

- The first time a tool meets a language it downloads that language's prebuilt grammar from this
  project's GitHub release (`github.com/sorcererdev/sorcerer/releases`), or, when that fails,
  fetches the grammar's source with `git` from `github.com` and compiles it. You can read
  [where this goes](install.md#behind-a-proxy-or-offline).
- The VS Code extension, when you set a tool `on` and none is found, checks the size of the
  program on the same releases, asks you, and then downloads it.
- A spellbook pack you list in config is fetched with `git` from the address you give.

Nothing else is sent by sorcerer's own code. There is no telemetry and no analytics: no code in this repository
reports usage, crashes or versions to anyone. (The Neovim plugin is a separate repository,
`sorcerer.nvim`, and is not covered by this statement.)

### What stays on your disk

Each run leaves files under `.sorcerer/state/` in the project; the folder ignores itself, so git
never shows it. They are for you, but they hold your code: a scry run log
(`.sorcerer/state/scry/runs/`) has the whole prompt and the whole reply of each review call, so
it has **code snippets and your rules**. Before you paste a log, a finding or a doctor output
into a public issue, read it and cut what you would not show a stranger.
