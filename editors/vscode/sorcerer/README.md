# Sorcerer Tools for VS Code

[Sorcerer](https://github.com/sorcererdev/sorcerer) in VS Code, in one extension, Sorcerer Tools (`sorcererdev.sorcerer-tools`; its settings and commands are
`sorcerer.…`, as before):

- **scry** reviews what you save and puts each verified finding on its line;
- **conjure** writes one small change through the editor, and offers Undo, Try harder and Show why;
- **spellbook** generates code from a project's generators, with holes to fill, and shows its rules in Problems;
- **lackey** is a coding agent whose whole interface is your editor.

Each tool runs its own program (`scry`, `conjure`, `spellbook`, `lackey`), found from its
`sorcerer.<tool>.path` setting, then `PATH`, then `~/.cargo/bin` and `~/.local/bin`.
`sorcerer.<tool>.enabled` says whether a tool starts in this window: `whenInstalled` (the default)
starts it when its program is found and says nothing when it is not, `on` starts it and offers to
download the program when it is not found, and `off` leaves it out. A change applies after a
reload. A key or command of a tool that is not running says why, and how to turn it on.

This extension replaces the four it was made from (`sorcererdev.scry`, `sorcererdev.conjure`,
`sorcererdev.spellbook` and `sorcererdev.lackey`). Every command id they had is still here. Their
settings are now under `sorcerer.` (`scry.path` is `sorcerer.scry.path`); a setting under its old
name is still read while the new one is unset. The first time this extension starts, each tool
whose old extension is installed is set to `on`. An old extension that still runs (not yet
updated) keeps its tool from starting here, and a warning offers to uninstall it. Each old
extension updates to an empty one that depends on this one and runs nothing: you can leave it, or
uninstall it, and this extension stays.
It also replaces Sorcerer 0.17.0 (`sorcererdev.sorcerer`, on Open VSX only), its name before the
Marketplace refused it: that one updates to an empty extension too, and while 0.17.0 still runs
this extension starts nothing beside it and says so once in each window.
`ctrl+m u` is one chord now: it undoes the last change, whichever tool made it, and the next
`ctrl+m u` the change of the tool before it.

## Scry

[Scry](https://github.com/sorcererdev/sorcerer) in VS Code. Save a file and scry reviews what
changed; each verified finding appears on its line as a diagnostic (source `scry`: an error for
a bug, a warning for the rest). When there is nothing to say, nothing is shown. The line also
has a gutter icon by the finding's kind and the finding's first sentence after it, in the
theme's colour; a spellbook rule finding has a `≡` in the gutter. `sorcerer.scry.signs` and
`sorcerer.scry.text` switch them: turn the text off when Error Lens (or another extension that
shows diagnostics at the end of the line) shows the finding there too, or you see it twice.

`ctrl+m h` (**Sorcerer: Show the keys**) lists every key of the extension, and **Sorcerer: Check
the setup** says which program each tool runs and what its `doctor` prints.

The extension is thin: it starts `scry lsp` for each workspace folder and VS Code does the
rest. Quick fixes on a finding offer Show why, Show code and Dismiss; the first time a project's
own config asks for something that runs code, scry asks whether to trust the project.

### Keys

The same letters as the Neovim plugin's `<leader>m` keys, under **scry** in the Command Palette:

| keys | does |
|---|---|
| `ctrl+m w`, `ctrl+m s w` | why is this flagged? (**scry: Show why** on the line) |
| `ctrl+m s r` | review this file now (a file with unsaved changes is saved, which reviews it) |
| `ctrl+m s x` | dismiss the finding, here or everywhere |
| `ctrl+m s l` | list findings (the Problems view) |
| `ctrl+m s c` | show the code the finding cites |

On macOS `ctrl` is the Control key, not Command. On Windows and Linux `ctrl+m` alone is VS Code's
"Toggle Tab Key Moves Focus"; as the first key of a chord it no longer does that. Change a
binding in Keyboard Shortcuts (search `scry.keys`).

### Install the binary

```sh
## macOS and Linux
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-scry-installer.sh | sh
```

```powershell
## Windows
powershell -ExecutionPolicy ByPass -c "irm https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-scry-installer.ps1 | iex"
```

With Rust: `cargo install sorcerer-scry`.

The installers put `scry` in `~/.local/bin`, where the extension looks too.

The extension finds `scry` from the `sorcerer.scry.path` setting, then `PATH`, then
`~/.cargo/bin` and `~/.local/bin`. If it finds none it starts no scry, or, with
`sorcerer.scry.enabled` set to `on`, offers to download this version's binary.

### API keys

scry reads its API keys (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `JEV_API_KEY`) from the
environment. On macOS, VS Code started from the Dock copies the login shell's environment
(`~/.zshrc`) at start-up, so a key set there is seen. If scry says
`scry is not reviewing: no JEV_API_KEY. Run "scry doctor".`, set the key in `~/.zshrc` and
restart VS Code, or open the project from a terminal with `code .`.

### Settings

- `sorcerer.scry.path`: the `scry` binary (empty: look it up). Read from your user settings only.
- `sorcerer.scry.signs` (on) and `sorcerer.scry.text` (on): the gutter icons and the first sentence after the line.

## Conjure

[Conjure](https://github.com/sorcererdev/sorcerer) in VS Code. Put the cursor in a function (or
select lines), open the quick fixes, and run **Conjure here**: conjure writes one small change
through the editor, in every file it touches, unsaved. On a line with a scry finding, **Conjure
for this finding** does the same for that finding.

The extension is thin: it starts `conjure lsp` for each workspace folder and VS Code does the
rest. A **mark** (a diagnostic of source `conjure`, in the Problems panel and on the first
changed line of each file) says what the change did and what it cost, and offers **conjure:
Undo**, **conjure: Try harder** (undo, then a stronger model), **conjure: Show why** and
**conjure: Show &lt;file&gt;** for each other file. Marks clear when you save, undo or take the
next change. Conjure needs `claude` on your PATH (signed in) and a project you have trusted
(`conjure trust` in it); `conjure doctor` checks both.

### Keys

With the cursor in a function (or lines selected), each chord runs the action the lightbulb
would offer:

| keys | does |
|---|---|
| `ctrl+m n`, `ctrl+m c n` | next step (**Conjure here**) |
| `ctrl+m c t` | try the change again with more effort (**conjure: Try harder**) |
| `ctrl+m c u` | undo the change on this line (**conjure: Undo**) |
| `ctrl+m c w` | why this step (**conjure: Show why**) |
| `ctrl+m u` | undo the last change, whichever tool made it (conjure's own Undo on its mark) |

They are the same letters as the Neovim plugin's `<leader>m` keys; in the Command Palette they
are under **conjure** (**conjure: Next step**). On macOS `ctrl` is the Control
key, not Command. A line that offers no such action says so in the status bar.

A conjured change's mark also draws a green sparkle in the gutter and a green tick in the
overview ruler, so it reads apart from the squiggles of other diagnostics.

**`ctrl+m` and Tab.** On Windows and Linux, `ctrl+m` is VS Code's own "Toggle Tab Key Moves
Focus"; as the first key of a chord, it no longer does that. To keep it, or to use other keys,
open Keyboard Shortcuts (`ctrl+k ctrl+s`), search `conjure.keys`, and change or remove a binding;
or put your own in `keybindings.json`:

```json
{ "key": "ctrl+alt+c", "command": "conjure.keys.here", "when": "editorTextFocus" }
```

### Install the binary

```sh
## macOS and Linux
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-conjure-installer.sh | sh
```

```powershell
## Windows
powershell -ExecutionPolicy ByPass -c "irm https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-conjure-installer.ps1 | iex"
```

With Rust: `cargo install sorcerer-conjure`.

The extension finds `conjure` from the `sorcerer.conjure.path` setting, then `PATH`, then
`~/.cargo/bin` and `~/.local/bin`. If it finds none it starts no conjure, or, with
`sorcerer.conjure.enabled` set to `on`, offers to download this version's binary, checked against
its checksum.

### Settings

- `sorcerer.conjure.path`: the `conjure` binary (empty: look it up). Read from your user settings only.

## Spellbook

[Spellbook](https://github.com/sorcererdev/sorcerer) in VS Code: a project's generators with holes
to fill, and its rules in Problems.

**Spellbook: New** picks one of the project's generators (`.sorcerer/spellbook/generators/`), asks
its inputs, shows the plan (each new file as a read-only preview, coloured as its language) and,
on **Apply**, writes the files. The opened file's holes become VS Code's own snippet
placeholders: the first is selected, typing replaces it, `Tab` and `Shift+Tab` move between them,
and the status bar says which hole you are in and what it wants. **spellbook: Check the project's rules** runs the
project's rules (`.sorcerer/spellbook/rules.toml`) over the whole folder into Problems.
On a finding's line the lightbulb offers its **fix** (`ctrl+m f`, fix this, runs the first): the plan shows with a diff for each changed file, and Apply changes the open files in the editor (`ctrl+z` takes it back).

**Owned regions** (`.sorcerer/spellbook/regions.toml`) are kept as you save: write or delete a
file a region lists and save, and the region's block is refreshed, in the editor when its file is
open (unsaved, one `ctrl+z` takes it back), on disk when it is not; the status bar says
`spellbook: synced region modules in src/booking/commands/mod.rs (+1 −0)`. With
`[spellbook] sync_on_save = false` in `.sorcerer/config.toml` a stale block is a `region-stale`
problem instead, whose quick fix is **Sync region NAME**. **spellbook: Sync regions** refreshes every
region the same way: the plan, then Apply.

The extension is thin: it starts `spellbook lsp` for each workspace folder and asks it. Spellbook
calls no model; the extension holds no key. A hole's line offers **Conjure here** when conjure runs.

### Keys

| keys | does |
|---|---|
| `ctrl+m g`, `ctrl+m b g` | **Generate…**: pick a generator and write its files |
| `ctrl+m f` | **Fix this**: the finding's spellbook fix on the cursor's line, else the line's preferred quick fix |
| `ctrl+m b f` | **Fix**: the spellbook fix only |
| `ctrl+m b k` | **Check the project's rules** into Problems (an open file is checked as you type) |
| `ctrl+m b s` | **Sync regions**: refresh the owned regions |
| `ctrl+m b h` | **List holes**: the holes still open, in a picker |
| `ctrl+m t`, `ctrl+m b t` | **Test here**: run the test under the cursor (or the code's tests) |
| `ctrl+m shift+t`, `ctrl+m b shift+t` | **Test this file** |
| `ctrl+m j`, `ctrl+m b j` | **Go to the tests**, or from a test to the code (a quick pick when there are several; a new unsaved file when the counterpart does not exist yet) |
| `ctrl+m r`, `ctrl+m b r` | **Show the test results**: open the results document, or close it when it is the active editor |
| `ctrl+m u` | undo the last change, whichever tool made it (for spellbook's: VS Code's undo in each file it changed) |
| `ctrl+m n` | next step (**Conjure here**), on a hole too (from conjure) |

They are the Neovim plugin's `<leader>m` keys, under **spellbook** in the Command Palette, and work while the cursor is in an editor (in the
integrated terminal `ctrl+m` is Enter). On macOS `ctrl` is the Control key, not Command.

**`ctrl+m` and Tab.** On Windows and Linux, `ctrl+m` is VS Code's own "Toggle Tab Key Moves
Focus"; as the first key of a chord, it no longer does that. To keep it, or to use other keys,
open Keyboard Shortcuts (`ctrl+k ctrl+s`), search `spellbook.`, and change or remove a binding; or
put your own in `keybindings.json`:

```json
{ "key": "ctrl+alt+n", "command": "spellbook.new", "when": "editorTextFocus" }
```

`spellbook.new` takes arguments that skip questions:

```json
{ "key": "ctrl+alt+g", "command": "spellbook.new", "when": "editorTextFocus",
  "args": { "generator": "command", "inputs": { "service": "booking" } } }
```

### Tests

Spellbook runs the project's tests (the language's test command, or the project's own `[test]`
config) and draws the run as it goes. Besides the chords above, the Command Palette has
**spellbook: Test the project**, **Test again** (the last run again), **Test the failed tests
again** and **Stop the tests**. The lightbulb on a line of a paired file offers the same
(`spellbook: Test here`, `Test this file`, `Go to tests` / `Go to the code`).

The run is drawn in a read-only document, `spellbook-tests:results`, that opens beside the editor
(without taking focus) when a run starts: passed, failed and broken tests in the theme's test
colours, failure messages in bold, and the output of a failure folded under it. A line that has a
place in the code is a link (`ctrl+click`). Failures are also in Problems. The last line lists
the keys, which work in the results: `enter` goes to the line's place, `r` runs again, `f` the
failures only, `x` stops, `q` closes (`r`, `f`, `x` and `enter` are also buttons in the title bar; `q` is key-only).

`sorcerer.spellbook.saveBeforeTest` (on) saves the file you are in before **Test here** or **Test this
file**, since the tests run on what is on disk.

### Install

Install the extension from the Marketplace (VS Code forks such as VSCodium get it from Open VSX), if you have not:

```sh
code --install-extension sorcererdev.sorcerer-tools
```

and the program. macOS and Linux:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-spellbook-installer.sh | sh
```

Windows (PowerShell):

```powershell
powershell -ExecutionPolicy ByPass -c "irm https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-spellbook-installer.ps1 | iex"
```

Or with Rust: `cargo install sorcerer-spellbook`. To build the extension yourself, see Development below.

The extension finds `spellbook` from the `sorcerer.spellbook.path` setting, then `PATH`, then
`~/.cargo/bin` and `~/.local/bin`. With none it starts no spellbook, or, with
`sorcerer.spellbook.enabled` set to `on`, offers to download it, or tells you the install line above.

### Trust

A project whose own config could run a program (a provider `runner` or `url`, a grammar of its
own) must be trusted first: until then the server says `spellbook: this project is not trusted;
run "spellbook trust" in it`. Run `spellbook trust` in a terminal in the project.
`spellbook doctor` on the command line checks the rest; the server's log is the Output channel
**Spellbook**.

### Settings

- `sorcerer.spellbook.path`: the `spellbook` binary (empty: look it up). Read from your user settings only.
- `sorcerer.spellbook.holeSession` (on): after New, the opened file's holes as snippet placeholders.
- `sorcerer.spellbook.saveBeforeTest` (on): save the file before running its tests.
- `sorcerer.spellbook.conjureHoles` (off): after New, run conjure on the first hole instead (needs the
  conjure running).

## Lackey

[Lackey](https://github.com/sorcererdev/sorcerer) in VS Code: a coding agent whose whole
interface is your editor (an early release). There is no chat. Write in your code (a comment, a
sentence in a docstring, a function whose body is `pass`) and lackey answers where you wrote,
offers to do what you asked, and when you accept, works in your buffers while you keep typing.
Everything it makes is a change in your editor, unsaved, that you review, edit and undo.

**It runs Claude Code on your own subscription.** Each task you accept is one Claude Code session
(`claude -p`, started by lackey in your project) on your own login, so you need
[Claude Code](https://docs.anthropic.com/en/docs/claude-code) installed and signed in (`claude` on
your `PATH`). Tasks count against your Claude usage; lackey caps each one (2.00 dollars of
usage by default, `budget_per_task`) and `lackey cost` shows what it spent. Answering
questions and checking claims use the provider in your Sorcerer config, and the triage that
finds them uses Jev (`JEV_API_KEY`; free sign-up at [typesafe.ai](https://typesafe.ai), then
`export JEV_API_KEY=…` in your shell profile and restart VS Code); without it only empty
function bodies are offered.

**Your first offer.** In a Python file (or any code language sorcerer ships, in its own comment),
on a line of its own at the end (not inside a function), write `# Add a median(prices) function
that returns the middle price.` and stop typing. About two seconds later a faint hint appears (source `lackey`, message `I can do this: “add a median(prices) function that returns the…” · ~$0.50 · sonnet`);
`ctrl+m a` runs it. A comment inside a function that describes a change may be read as an aside
and get no offer: put the request above the function, or label it with `ctrl+m l l`. The whole
path is in [Getting started](https://github.com/sorcererdev/sorcerer/blob/main/book/user/src/lackey.md#getting-started).

The extension is thin: it starts `lackey lsp` for each workspace folder and VS Code does most
of the rest. **Marks** are diagnostics of source `lackey` (the Problems panel, the squiggles,
the hover); their **code actions** are the lightbulb's: `lackey: do this: “…” · ~$0.50 · sonnet`,
*Show code*, *Open the answer*, *Put inline*, *Move to a note*, *Dismiss*, the four labels (`lackey: this was a question` …),
and on a finished task's mark *Show diff*, *Undo this task* and *Show journal*; *Stop this task*
on any line while one runs. A question the agent asks on a line is a mark there with one action
per option; a command it wants to run is asked in a notification with buttons. The status bar
says what a running task does; a click on it opens the **Lackey task** view in the Explorer (also `ctrl+m l t`): the task's steps, question, files (with their diffs and saves) and journal.

What the extension draws itself:

- the grey `⟳ lackey: writing…` after the line being written;
- **ghost lines**: a line the agent suggests you type, as grey text after the line it belongs
  under (`⤷ …`, the whole of it on hover); your next edit of that line takes it away;
- the agent's **notes**, opened in the column beside your code;
- **Show diff**: VS Code's diff view of the file before the task against the live buffer, in a
  tab of its own;
- a violet sparkle in the gutter (and a tick in the overview ruler) on each file's first line a
  finished task changed.

### Keys

The same letters as the Neovim plugin's `<leader>m` keys, each running the action the lightbulb
would offer on the cursor's line:

| keys | does |
|---|---|
| `ctrl+m a`, `ctrl+m l a` | do this, whatever its price; on a question of lackey's or the answer you typed under it, send the answer |
| `ctrl+m l r` | go to lackey's question: the cursor lands on the answer line under it |
| `ctrl+m q`, `ctrl+m l q` | stop the running task |
| `ctrl+m l d` | show the diff of the task in this file |
| `ctrl+m l z` | undo the task |
| `ctrl+m l j` | the task's journal |
| `ctrl+m l t` | the task view: steps, question, files and journal of the running task |
| `ctrl+m l o` | open the answer: the note Jev placed an answer in, beside your code |
| `ctrl+m l x` | dismiss lackey's answer or verdict on the line |
| `ctrl+m l l` | label what you wrote: the four labels, to pick one |
| `ctrl+m u` | undo the last change, whichever tool made it (for lackey's: undo the task) |

In the Command Palette they are under **lackey** (**lackey: Do this**).

On macOS `ctrl` is the Control key, not Command. A line that offers no such action says so in the
status bar. On Windows and Linux `ctrl+m` alone is VS Code's "Toggle Tab Key Moves Focus"; as
the first key of a chord it no longer does that. Change or remove a binding in Keyboard
Shortcuts (search `lackey.keys`).

### Permission questions

Every command the agent wants to run is asked: *Allow once*, *Always for this project (…)* or
*Deny*, in a notification with those buttons. Closing it, or leaving it for two minutes, is a
deny. With VS Code's *Do Not Disturb* on, the notification is hidden in the notification centre
(the bell), so the command waits there and is denied when the two minutes are up.

### Install

Install the extension from the Marketplace (VS Code forks such as VSCodium and Cursor get it from
Open VSX), or the `.vsix` attached to the GitHub release with `codium --install-extension
sorcerer-tools-<version>.vsix`.

```sh
code --install-extension sorcererdev.sorcerer-tools
```

and the program. macOS and Linux:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-lackey-installer.sh | sh
```

Windows (PowerShell):

```powershell
powershell -ExecutionPolicy ByPass -c "irm https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-lackey-installer.ps1 | iex"
```

Or with Rust: `cargo install sorcerer-lackey`.

The extension finds `lackey` from the `sorcerer.lackey.path` user setting, then `PATH`, then
`~/.cargo/bin` and `~/.local/bin`. With none it starts no lackey, or, with
`sorcerer.lackey.enabled` set to `on`, offers to download it, or tells you the install line
above. lackey needs `claude` on your PATH (run `claude` once and log in) and, if the
project's own `.sorcerer/config.toml` runs a program or sends your key somewhere, that you trust
it (`lackey trust`). `lackey doctor` checks both, and says whether trust is needed. See the
[user book](https://github.com/sorcererdev/sorcerer/blob/main/book/user/src/lackey.md).

## Development

`npm ci`, then `npm run lint`, `npm run test:unit`, `npm run build`. `npm run test:e2e` downloads
a VS Code (the first time) and runs seven suites in turn, each in a VS Code of its own with its own
tools set to `on` and the others to `off` (conjure's suite runs spellbook too, for `ctrl+m u`).
`SORCERER_E2E_SUITES`, a comma list of `scry`, `scry-download`, `conjure`, `spellbook`, `model` and
`lackey`, picks some. The suites run scry against a Python stand-in for `scry lsp`
(`test/fake-lsp`), the others against the real servers with a fake `claude` (build them first:
`cargo build -p sorcerer-scry -p sorcerer-conjure -p sorcerer-spellbook`,
`cargo build -p sorcerer-models --bin fake-claude` and
`cargo build -p sorcerer-lackey --features fake-claude`). Press F5 to run the extension.
`npm run package` makes the `.vsix`.
