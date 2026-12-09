# Sorcerer

Sorcerer is a set of small tools that read your code in your editor and on the command line;
**start with scry, which reviews your uncommitted change** before you push.

| tool | what it does, in plain words | start here? |
|---|---|---|
| **scry** (review) | reads what you changed and puts each problem it can stand behind on its line | yes |
| **lackey** (editor agent) | a coding agent with no chat: you write a request in your code, it answers or does it there | if you want an agent in your editor |
| **conjure** (one small edit) | writes one small change where you ask, in your buffer, with an Undo | for one change at a time |
| **spellbook** (project conventions) | writes every file of a repeated pattern from a template, and checks the pattern holds | if you have repeated file patterns |

They share one core and talk through files in `.sorcerer/`. The tools run on your own Claude
Code login or Anthropic API key.

**Status:** pre-1.0. Config, output and editor keys may change between releases; see the
[CHANGELOG](CHANGELOG.md). Lackey is the newest, an early release. Windows, macOS and Linux.

**Languages:** 31 (25 code languages reviewed and conjured in, including Python, Rust,
TypeScript, JavaScript, Go, Java, C#, C, C++, Kotlin, Swift, Ruby and PHP, and 6 formats
that get spellbook's rules (and, except JSON, lackey's comments): HTML, CSS, Markdown, YAML, TOML and JSON).
[Languages](book/user/src/languages.md) has the list and what each tool does in each; any
other tree-sitter language is [two files away](book/user/src/adding-a-language.md).

**Contents:** [Before you start](#before-you-start) · [Install](#install) ·
[Get started](#get-started) (on [your own project](#on-your-own-project)) ·
[Privacy and data](#privacy-and-data) · [In your editor](#in-your-editor) ·
[What it costs](#what-it-costs) · [When something is wrong](#when-something-is-wrong) ·
[Feedback](#feedback) · [For contributors](#for-contributors)

**The user book** has a chapter for each tool: [Scry](book/user/src/scry.md) (and
[in your editor](book/user/src/editor.md)), [Conjure](book/user/src/conjure.md),
[Lackey](book/user/src/lackey.md), [Spellbook](book/user/src/spellbook.md), plus
[what Sorcerer is](book/user/src/what-sorcerer-is.md),
[install, upgrade and uninstall](book/user/src/install.md),
[configuration](book/user/src/configuration.md) and
[troubleshooting](book/user/src/troubleshooting.md). Here to try Lackey? Go to
[Get started > Lackey](#lackey), then [its chapter](book/user/src/lackey.md).

## Before you start

- **git.** The tools find your project and your changes through it.
- **A model account:** [Claude Code](https://claude.com/claude-code) signed in (`claude` works
  in your terminal), or `ANTHROPIC_API_KEY` set. Lackey runs Claude Code itself, so it needs
  `claude` signed in; an API key alone is not enough for it. On a Claude Code login, sorcerer's work is
  Claude Code usage and counts against your plan's limits; with an API key, Anthropic bills you.
- **A free Jev key** from [typesafe.ai](https://typesafe.ai), set as `JEV_API_KEY`. Jev is a
  hosted service that answers sorcerer's yes-or-no questions: is this finding a nitpick, are
  these two the same, is this text a request. **Scry does not run without it.** Lackey runs
  without it but offers only empty function bodies. Conjure uses it only to check code its
  writer dropped on a retry. Spellbook calls no model and needs no key. What Jev is sent is in
  [Privacy and data](#privacy-and-data).
- **A machine we build for:** macOS (Apple silicon or Intel), Linux (x86-64 or arm64, glibc) or
  Windows (x86-64). There is no musl (Alpine) build and no Windows on Arm build; `cargo install`
  builds from source elsewhere.
- **For the editors:** VS Code 1.91 or newer, or Neovim 0.10 or newer.

## Install

Each tool is one program. Install the ones you want (you can start with just scry; the VS Code
extension runs whichever you installed).

macOS and Linux:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-scry-installer.sh | sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-conjure-installer.sh | sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-spellbook-installer.sh | sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-lackey-installer.sh | sh
```

Windows (PowerShell):

```powershell
powershell -ExecutionPolicy ByPass -c "irm https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-scry-installer.ps1 | iex"
powershell -ExecutionPolicy ByPass -c "irm https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-conjure-installer.ps1 | iex"
powershell -ExecutionPolicy ByPass -c "irm https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-spellbook-installer.ps1 | iex"
powershell -ExecutionPolicy ByPass -c "irm https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-lackey-installer.ps1 | iex"
```

Or with Rust: `cargo install sorcerer-scry sorcerer-conjure sorcerer-spellbook sorcerer-lackey`.

The installers put `scry`, `conjure`, `spellbook` and `lackey` in `~/.local/bin` and need neither Rust nor a C
compiler. They end by telling you to open a new terminal or run a `source` line; do that, then
check:

```sh
scry --version
```

If that says "command not found", `~/.local/bin` is not on your PATH yet.

**Upgrade:** run the same install line again (`cargo install --force …` with Rust).
**Uninstall:** delete the programs, the grammar cache and each project's `.sorcerer/state/`.
**Behind a proxy or offline:** download the archive yourself and put the program on your PATH.
The first time a tool meets a language it downloads that language's grammar once from GitHub
releases and caches it, and compiles it with a C compiler if the download fails. The paths and
the details are in [Install, upgrade and uninstall](book/user/src/install.md).

## Get started

You need the model account and the Jev key from [Before you start](#before-you-start), set once.
Put `JEV_API_KEY` in your shell profile (`~/.zshrc`, `~/.bashrc`).

The block below needs a Unix shell such as bash or zsh (on Windows, Git Bash or WSL) and a git `user.name` and
`user.email` (`git config --global user.name …`), or its `git commit` fails.

Then try it on a small project. Make one:

```sh
mkdir my-project && cd my-project && git init
mkdir src
cat > src/cart.py <<'PY'
def total(prices, discount):
    """Sum prices and apply a percentage discount."""
    s = 0
    for p in prices:
        s += p
    return s - s * discount / 100


def average(prices):
    return total(prices, 0) / len(prices)
PY
git add . && git commit -m "start"
```

**Check that everything is in place.** Every row should say `ok`; a row that does not says
what to fix (for example `provider FAIL no model provider: put claude on PATH or set
ANTHROPIC_API_KEY`):

```sh
scry doctor
```

```text
git        ok    /usr/bin/git
provider   ok    claude (claude is on PATH)
jev        ok    jev (JEV_API_KEY is set)
languages  ok    python load (downloaded)
...
```

(The first time it meets a language it downloads that language's grammar, which takes a
moment.)

**Make a mistake, and let scry find it.** Scry reviews what you changed since your last
commit. Break `average` so it divides by one too many:

```sh
sed -i.bak 's|len(prices)|(len(prices) - 1)|' src/cart.py && rm src/cart.py.bak
scry
```

```text
src/cart.py:9  bug  average divides the total by len(prices) - 1 instead of len(prices), so it no
                    longer returns the arithmetic mean (e.g. [10,20,30] gives 30.0 instead of 20.0).
                    ...  (0.98)
  evidence: src/cart.py:9-10
  scry why 7386d0
1 finding, 1 unit looked at, $0.02
```

Your wording and id will differ. When scry has nothing to say it prints nothing. It exits 1 while
a finding is open, so it works in scripts and hooks.

**No output?** The model can miss a mistake, and a run with nothing to say prints nothing. `scry -v`
streams what the run did, and `scry log` prints the last run's log: its *Scope* section shows
which files were looked at. Change the file again and rerun.

Scry creates `.sorcerer/state/` in the project to remember what it found and spent. That folder
holds its own `.gitignore` (a single `*`), so git never shows it, and scry writes nothing else
until you add config.

**The everyday commands:**

```sh
scry why 7386d0       # the reasoning and evidence behind a finding (use the id it printed)
scry dismiss 7386d0   # the finding is wrong: it stays quiet from now on
scry list             # the findings it remembers
scry cost             # what you have spent, a day a row
```

**Ask conjure for a change.** Give it a file and a line, or a scry finding. From the command
line it only prints the change and touches nothing:

```sh
conjure src/cart.py:9
conjure --finding 7386d0 src/cart.py:9
```

```text
goal: Restore the divisor in average to len(prices) so it returns the arithmetic mean again.
--- src/cart.py
@@ -7,4 +7,4 @@
 
 
 def average(prices):
-    return total(prices, 0) / (len(prices) - 1)
+    return total(prices, 0) / len(prices)
parses
haiku · $0.000 · 2 s
```

To get the change into your file, use conjure in an editor (below): it lands in your buffer,
unsaved, with an Undo.

### On your own project

Do the same in a repository of yours:

```sh
cd your-repo
scry doctor                        # every row ok; a row that is not says what to fix
scry --since main --budget 0.50    # review what your branch changed since it left main
```

`--budget` is the most this run may spend, in dollars (by default a day's cap of $3.00 holds
too). On a big branch the run may stop short and say so on stderr:
`scry: the day's cap stopped 12 units; they wait for the next run` (with `--budget` it says "the
budget or the day's cap"). A *unit* is a function, method or class: scry reviews one at a time. The units it held back are not lost: run the same command again, with a
larger `--budget` or the next day, and it reviews only what is left. `scry -v` shows what each run
did, and `scry cost` what you have spent.

### Lackey

Lackey needs its program, Claude Code and a Jev key. The full path, with what to type and
what you see, is [Getting started in the Lackey chapter](book/user/src/lackey.md#getting-started);
in short:

1. Install `lackey` (the installer line above), and [Claude Code](https://docs.anthropic.com/en/docs/claude-code).
   Run `claude` once in a terminal and log in: lackey runs your tasks on your own login.
2. Get a free Jev key at [typesafe.ai](https://typesafe.ai) and `export JEV_API_KEY=…` in
   your shell profile (Jev reads what you write; without it only empty function bodies are
   offered).
3. In your project, `lackey doctor`: every row `ok` (a `warn` row says what lackey will not
   do, and how to fix it).
4. Turn it on in your editor ([Neovim](#neovim) or [VS Code](#vs-code), below).
5. At the end of `src/cart.py`, on a line of its own, write
   `# Add a median(prices) function that returns the middle price.` and stop typing. About two
   seconds later a faint `lackey: I can do this · ~$0.50 · sonnet` hint appears; `<leader>ma`
   (VS Code `ctrl+m a`) runs it, and the change lands in your buffer, unsaved, with a `✦` mark
   that offers *Show diff* and *Undo this task*. Save to keep it.

`.sorcerer/` appears in your project after the first run: commit `config.toml` and `notes/` if
you like; `state/` ignores itself.

### Spellbook

Spellbook calls no model and needs no key. A generator, a folder under
`.sorcerer/spellbook/generators/<name>/`, writes every file of a convention; the chapter walks
through writing one. Then `spellbook new <name> --set input=value --plan` shows what it would
write (an input you left out is named with its choices), the same without `--plan` writes it,
`spellbook check` checks the rules, and `spellbook doctor` checks the setup. All of it is in
[the Spellbook chapter](book/user/src/spellbook.md).

### When it asks you to trust a project

A project's own `.sorcerer/config.toml` can name a program to run or a URL to send your code
and key to. Sorcerer will not do that until you say so, once per project:

```sh
scry trust        # or: conjure trust
```

`scry doctor` shows a `trust` row that says where the project stands. A project that sets
none of these (like the one above) needs no trust. `scry trust --revoke` takes it back. The
editor's conjure also needs the project trusted.

## In your editor

Both editors start the language servers (`scry lsp`, `conjure lsp`) for you, so install the
binaries first (above). Save a file and scry's findings appear on their lines. Put the cursor in
a function (or select lines), open the quick fixes (the lightbulb, or `Ctrl+.` / `Cmd+.`), and
run **Conjure here**; on a line with a scry finding, **Conjure for this finding**. The change
lands in your buffers, unsaved, with a mark that offers **Undo**, **Try harder**, **Show why**.
On a finding, the same menu has **Show why**, **Show code** and **Dismiss**.

### VS Code

Install **Sorcerer Tools** (`sorcererdev.sorcerer-tools`), one extension for scry, conjure,
spellbook and lackey, from the Extensions view (the Marketplace; VS Code forks such as VSCodium
and Cursor get it from Open VSX), or from a terminal:

```sh
code --install-extension sorcererdev.sorcerer-tools
```

It replaces the four extensions `sorcererdev.scry`, `sorcererdev.conjure`,
`sorcererdev.spellbook` and `sorcererdev.lackey`, and Open VSX's `sorcererdev.sorcerer` (0.17.0):
updating one of those installs Sorcerer Tools, and your settings under the old names still work
(see [Editors](book/user/src/editor.md#vs-code)).

- **Which tools run.** `sorcerer.<tool>.enabled` (`sorcerer.scry.enabled`, …): `whenInstalled`,
  the default, runs each tool whose program is found and says nothing about the rest; `on` also
  offers to download a missing program; `off` leaves the tool out. A key of a tool that is not
  running says why, and how to turn it on.
- **Finding the program.** The extension looks for `scry`, `conjure`, `spellbook` and `lackey`
  in the setting `sorcerer.<tool>.path` (your user settings only), then on PATH, then
  `~/.cargo/bin` and `~/.local/bin`. With a tool `on` and no program found, it offers to
  download that version for you, checked against its sha256.
- **Keys** are `ctrl+m` chords, the same letters as Neovim's `<leader>m` keys: `ctrl+m a` runs
  lackey's offer, `ctrl+m n` asks conjure for the next step, `ctrl+m u` undoes the last change
  (whichever tool made it; again, the one before), and each product has a group (`ctrl+m s` scry, `ctrl+m c` conjure, `ctrl+m b` spellbook,
  `ctrl+m l` lackey); the table is in [Editors](book/user/src/editor.md#keys).
- **API keys.** VS Code copies the environment of your login shell when it starts. Put
  `JEV_API_KEY` and `ANTHROPIC_API_KEY` in your shell's profile (`~/.zshrc`, `~/.profile`),
  then quit VS Code completely and start it again. Started from a launcher or the Dock, it may
  not see keys set only in a terminal session.

### Neovim

Needs Neovim 0.10 or newer. With [lazy.nvim](https://github.com/folke/lazy.nvim), the plugin
[`sorcerer.nvim`](https://github.com/sorcererdev/sorcerer.nvim). Turn on the tools you
installed (scry is on by default; conjure, spellbook and lackey are off):

```lua
{
  "sorcererdev/sorcerer.nvim",
  opts = {
    scry = { enabled = true },      -- false if you did not install scry
    conjure = { enabled = true },
    lackey = { enabled = true },
  },
  keys = {
    -- the plugin binds `<leader>m…` keys for the tools you turn on (see sorcerer.nvim's
    -- README); `<leader>ca` here is Neovim's own code-action menu, for everything else
    { "<leader>ca", vim.lsp.buf.code_action, mode = { "n", "v" }, desc = "Code action" },
  },
}
```

On a finding's line, `<leader>ca` offers Show why, Show code and Dismiss; in a function it
offers **Conjure here** (also `<leader>mn`, next step). Lackey's keys: `<leader>ma` runs an
offer, `<leader>mld` shows a task's diff, `<leader>mu` undoes the last change (a task, a
conjured change or a spellbook plan); the full table is in
[Editors](book/user/src/editor.md#keys). Lackey only? Use
`scry = { enabled = false }, lackey = { enabled = true }`, or the plugin says `scry` is not on
the path.

Neovim must be able to find `scry`, `conjure` and `lackey`: they are in `~/.local/bin`, so that folder
has to be on the PATH Neovim starts with. Started from a launcher rather than a terminal, it
often is not; then give the full path in `opts`:

```lua
scry = { cmd = { "/Users/you/.local/bin/scry", "lsp" } },
conjure = { enabled = true, cmd = { "/Users/you/.local/bin/conjure", "lsp" } },
```

Neovim also reads the API keys from the environment it started in. `:checkhealth sorcerer`
says whether it found the programs.

## What it costs

Sorcerer spends your model account, and keeps its own count.

- **A review** of a small change: about **$0.07** through the Anthropic API, or about **$0.04**
  of Claude Code usage.
- **A conjure:** about **$0.001**; **Try harder** (a stronger model) about **$0.03**.
- **A lackey task** is a Claude Code session on your own subscription: usage, not dollars,
  capped at **$2.00** of usage a task by default (`budget_per_task` under `[lackey]`).
  `lackey cost` shows it.
- **Caps**, so a bad day cannot run away: **$0.25 a review pass** and **$3 a day** by default
  (`budget_per_pass`, `budget_per_day` under `[scry]` in `.sorcerer/config.toml`).

`scry cost` and `conjure cost` show what was spent, a day a row.

## Privacy and data

Your code stays on your machine except where sorcerer's own code sends it to one of three places:

- **The model you chose:** Claude Code on your login, Anthropic's API, or an
  OpenAI-compatible server at the address you set. It gets your changed code, your rules and the
  files it reads (never `.env` files or `.sorcerer/state/`).
- **Jev, at `api.typesafe.ai`:** short texts, not your repository: for scry, each finding, the
  code it cites and your project's rules; for lackey, what you wrote and **the whole file** it is
  in; for conjure, only a retry's dropped code. What Typesafe keeps of it is set by its own terms
  at [typesafe.ai](https://typesafe.ai).
  <!-- OWNER: confirm what typesafe.ai keeps of Jev input -->
- **GitHub:** grammar libraries, and in the VS Code extension, program downloads.

Lackey's agent may also search and fetch the web. A project's own `.sorcerer/config.toml` can set
a provider's `url` or `runner`; the editor asks you to trust such a project, but **the command
line does not**, so read a cloned project's config before you run a tool in it
([trust](book/user/src/scry.md#trust)).

There is no telemetry and no analytics in this repository. Jev is required for scry, so there is
scry has no offline mode. The run logs under `.sorcerer/state/` hold code snippets and prompts: **redact
them before you paste one into a public issue.** The details, per tool, are in
[Privacy and data](book/user/src/what-sorcerer-is.md#privacy-and-data).

## When something is wrong

Start with the doctor: `scry doctor`, `conjure doctor`, `spellbook doctor` or `lackey doctor`.
Each prints a row for each thing the tool needs and says what to do about a row that is not `ok`;
run it in the terminal you start your editor from. The
[troubleshooting chapter](book/user/src/troubleshooting.md) has a table of what you see, what it
means and the fix, including Claude Code not signed in, a missing or refused Jev key, a grammar
that will not download, and a review the day's cap cut short. In short:

- **`lackey doctor`** checks `claude`, the model provider, `JEV_API_KEY`, its config and the
  trust; a `warn` row means lackey runs but does less.
- **The editor shows nothing.** Run the doctor in the same terminal you start the editor from;
  then check that the editor can find the program and the keys (the VS Code and Neovim notes
  above).
- **Run logs.** Every review writes a Markdown log to `.sorcerer/state/scry/runs/` in the
  project: what it looked at, what it asked, what it spent. `scry log` prints the latest;
  `conjure log` shows the last changes the editor recorded. They contain code.

## Feedback

Issues are the channel: [bug reports and first-run feedback](https://github.com/sorcererdev/sorcerer/issues/new/choose)
both have a form. Include the doctor's output; for the run log, read it first and redact code you
would not show a stranger. Security problems: see [SECURITY.md](SECURITY.md).

## For contributors

The user book above is plain Markdown that GitHub renders; `mdbook serve book/user` serves it
locally with search.

How it works is in `book/internals/` (build with `mdbook serve book/internals`; start with its
Architecture chapter). Scry's quality is measured by the eval
(`cargo test -p sorcerer-scry --test eval`), which replays recorded reviews of labelled cases
in Python and Rust (`corpus/scry/`).

## License

Apache-2.0. Contributions carry a DCO sign-off; see [CONTRIBUTING.md](CONTRIBUTING.md) and the
[Code of Conduct](CODE_OF_CONDUCT.md).
