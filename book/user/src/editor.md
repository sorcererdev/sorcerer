# Scry in your editor

Scry reviews as you work: you save a file, scry reviews the units you changed, and each
finding it can stand behind appears on its line. A save with nothing worth saying shows
nothing at all.

## What you see

You edit `cancel.rs` and save.

- **A status line**: `scry: reviewing 2 units` appears a couple of seconds after the save and
  says what the review found when it ends (`scry: 1 finding (convention) in cancel.rs`,
  `scry: 3 findings (2 bugs, 1 convention) in cancel.rs, routes.rs`, or `scry: no new findings`),
  then clears. It counts only what this review added, not findings still open from before; a
  review that failed says so, and one a newer save overtook ends quietly. It appears only when
  scry actually sends something to a model, so a save with nothing new to review shows nothing.
- **The unit under review**: grey text at the end of the first line of each unit scry sent to
  the model, `⟳ scry: reviewing…`, so you see where it is looking. It follows its line as you
  edit and goes when that review call ends (it finished, failed, or a newer save overtook it).
  It is drawn by the Neovim plugin and the VS Code extension, which tell the server so when
  they start; any other editor shows only the status line.
- **A finding**: a diagnostic on its line, from source `scry`. A bug is an error; every other
  issue type (`assumption`, `convention`, your project's own) is a warning. The message is the
  finding's statement, then `rule: <id>` when it cites one of your project's rules. Editors
  that show related locations (VS Code does) link the code it cites as evidence.
- **Nothing to say**: nothing. No "all clear", no count.
- **You edit the unit again**: the finding moves with its unit and, from your next save until
  the next review ends, says `(the code changed since this review)` on its last line (its
  code becomes `bug-stale`). The next review of that unit is shown the finding and judges it
  on the new code: it resolves it, or, when the problem is still there, keeps it on the new
  code, no longer marked stale. Undo your change
  so the unit is again what you committed, and the finding is resolved at the next save, with
  no model call. The same holds when the code comes back another way, such as `git checkout --
  .` with no save: the finding is resolved when the file is next opened (or saved, or shown
  after a pass), or, when the file is open, as soon as the editor reloads it from disk; the
  next `scry` run resolves it too. Redo the change and the next save
  reviews it again, so the finding returns.

A finding shows only after it passed the nitpick screen and, where it makes a claim that can
be checked, the claim check; a finding still waiting for its check is not shown. At most three
show in a file. These are the same rules `scry` follows in a terminal, and the editor and the
terminal share one store: `scry list` shows the same finding with the same id, and a dismissal
in either place holds in both.

Saves are reviewed one review at a time. Two quick saves (or your editor's autosave) become one
review, two seconds after the last. A save during a review waits for it, and if you change
every unit a running review call was sent, that call is stopped so your new code is reviewed
sooner. If a review cannot start at all (your config does not parse, say), the files you saved
are reviewed again at their next save. When a change is bigger than one review's budget (`budget_per_pass`), scry keeps going by
itself, one review after another, until the change is reviewed or the day's budget is spent.
The editor reviews within `[scry] budget_per_pass` and `budget_per_day`
([Scry](scry.md)).

## Setting it up

You need `scry` on your PATH:

```sh
# macOS and Linux
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-scry-installer.sh | sh
```

```powershell
# Windows
powershell -ExecutionPolicy ByPass -c "irm https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-scry-installer.ps1 | iex"
```

With Rust: `cargo install sorcerer-scry`. The installers put `scry` in `~/.local/bin` and need
neither Rust nor a C compiler: the grammars come prebuilt with the release.

And what `scry` itself needs: `JEV_API_KEY`, and Claude Code on PATH or
`ANTHROPIC_API_KEY` ([What sorcerer is](what-sorcerer-is.md)). Your editor starts `scry lsp`,
a language server, in the folder you open; you never run it yourself.

### Neovim

`sorcerer.nvim` (Neovim 0.10 or later), with lazy.nvim:

```lua
{
  "sorcererdev/sorcerer.nvim",
  config = function()
    require("sorcerer").setup({
      scry = {
        enabled = true,
        cmd = { "scry", "lsp" },
        signs = { bug = "!", assumption = "?", convention = "§", design = "~" },  -- false: plain diagnostics
        bug_text = true,   -- a bug's first sentence at the end of its line
      },
    })
  end,
}
```

Those are the defaults. The plugin starts `scry lsp` for every ordinary file buffer, at the
nearest directory upward holding `.sorcerer/`, else `.git`. Signs show one mark per finding
line by issue type (an issue type with no mark of its own gets `•`), tint the line number, and
dim a stale finding; Neovim's own sign and virtual text are turned off for scry's diagnostics
so nothing is drawn twice. No text in your buffer moves, not even the grey `⟳ scry: reviewing…`
(virtual text, in the `SorcererWorking` highlight, linked to `Comment`; its `⟳` spins while the
review runs, and `working = { animate = false }` in setup keeps it still). `require("sorcerer").status()` gives
`scry: reviewing 2 units` or an empty string, for your status line; any LSP progress display
(fidget, `vim.lsp.status()`) shows the same. `:checkhealth sorcerer` says whether `scry` is on
your PATH and its version.

Conjure is off until you turn it on (`conjure = { enabled = true }` in `setup()`); install it with
`sorcerer-conjure-installer` (the same line with `conjure` for `scry`) or `cargo install
sorcerer-conjure`. sorcerer.nvim binds the keys itself, under `<leader>m`, grouped by product
(see [Keys](#keys) below): `<leader>mn` asks conjure for the next step, `<leader>mu` undoes the
last change, `<leader>mct` tries the change again with more effort and `<leader>mcw` says why.
Set `keys = false`, or one key to `false`, to bind none; a key you already mapped is left alone
and listed by `:checkhealth sorcerer`. Neovim must find `scry` and `conjure` on the PATH it starts with
(`~/.local/bin`); started from a launcher it often cannot, so give `cmd = { "/full/path/to/scry",
"lsp" }`.

Lackey is off too (`lackey = { enabled = true }`); install it with
`sorcerer-lackey-installer` (the same line with `lackey` for `scry`) or `cargo install
sorcerer-lackey`. It runs Claude Code (`claude -p`) on your own subscription, so `claude` must
be installed and signed in. Its keys are `<leader>ma` (do this), `<leader>mq` (stop the running
task) and the `<leader>ml` group (see [Keys](#keys) and [Lackey](lackey.md#in-neovim)).

### VS Code

Install **Sorcerer Tools** (`sorcererdev.sorcerer-tools`) from the Extensions view (the
Marketplace; VS Code forks such as VSCodium and Cursor use Open VSX), or `code --install-extension
sorcererdev.sorcerer-tools`. It is one extension for all four tools: scry, conjure, spellbook and
lackey. (Its settings, commands and messages still say `sorcerer`: only the extension's name has
`Tools`, since the Marketplace's `sorcerer` belongs to another publisher.) VS Code copies the environment of your login shell when it starts, so put `JEV_API_KEY`
and `ANTHROPIC_API_KEY` in your shell's profile and restart VS Code completely.

**Which tools start.** Each tool has a setting `sorcerer.<tool>.enabled`
(`sorcerer.scry.enabled`, …) with three values:

| value | the tool |
|---|---|
| `whenInstalled` (the default) | starts when its program is found, and says nothing when it is not |
| `on` | starts, and offers to download its program when it is not found |
| `off` | does not start |

A change applies after a reload (**Developer: Reload Window**). So with nothing set, the
extension runs exactly the tools whose programs you have installed. The keys and commands of a
tool that is not running are still there, and say why it is not running and how to turn it on
(for instance `spellbook is not running because its program was not found; install it, or set
sorcerer.spellbook.enabled to "on" to be offered the download, then reload the window.`).

**Where it finds each program.** The extension looks for `scry` (`scry.exe` on Windows) in the
setting `sorcerer.scry.path`, then your PATH, then `~/.cargo/bin`, then `~/.local/bin` (where the
installers put it), then the binary it downloaded itself; the same for `conjure`, `spellbook` and
`lackey` under their own `sorcerer.<tool>.path`. A `sorcerer.<tool>.path` is read from your user
settings only: a workspace's `.vscode/settings.json` cannot choose the program the extension runs,
and in Restricted Mode the setting is not read at all. It starts one `scry lsp` per workspace
folder. The diagnostics, the lightbulb and the progress in the status bar are VS Code's own;
the grey `⟳ scry: reviewing…` after a unit's first line is the extension's (a text decoration in the
theme's `editorCodeLens.foreground` colour, italic, so a theme can change it), with a spinning
`$(sync~spin)` in the status bar while it is drawn.

**The looks of scry's findings.** Each line with a scry finding has a small icon in the gutter by
its kind (`!` a bug, `?` an assumption, `§` a convention, `~` a design remark, `•` anything
else; a small grey dot instead, whatever the kind, when the code changed since the review) and, after the line, the
finding's first sentence in the theme's own colour for its kind (error for a bug, warning for an
assumption or a design remark, information for a convention), cut to 60 characters with `…`.
A gutter icon is an image and cannot take a theme colour, so each icon comes in a light and a
dark form in VS Code's default colours; the words do follow your theme. A line with two findings
shows the first one. A spellbook rule finding has a `≡` in the gutter, in the colour of its
severity. Two settings switch the looks, and apply at once:

| setting | default | what it does |
|---|---|---|
| `sorcerer.scry.signs` | `true` | the gutter icons |
| `sorcerer.scry.text` | `true` | the first sentence after the line; turn it off when Error Lens or another extension shows the finding there too, or you see it twice |

**Moving from the four extensions.** Up to 0.16 each tool was an extension of its own
(`sorcererdev.scry`, `sorcererdev.conjure`, `sorcererdev.spellbook`, `sorcererdev.lackey`). Each of
those now updates to an empty extension, *Scry (moved to Sorcerer Tools)* and so on, which runs
nothing and depends on `sorcererdev.sorcerer-tools`, so VS Code installs Sorcerer Tools with it.
You can leave it, or uninstall it: Sorcerer Tools stays. (To remove Sorcerer Tools itself later,
uninstall these first; VS Code does not uninstall an extension another one depends on.)

- Your settings keep working. The old names (`scry.path`, `spellbook.conjureHoles`, …) are read
  while the new one (`sorcerer.scry.path`, `sorcerer.spellbook.conjureHoles`) is unset; once the
  new name is set, at any level (user, workspace or folder), it wins. VS Code marks the old names
  as deprecated in the Settings editor. They are read until 0.19; move to the new names before
  then.
- A program an old extension downloaded for you is not used: Sorcerer Tools keeps its own, so
  with `sorcerer.<tool>.enabled` at `on` its first start offers its version's download (a program
  on your PATH, or installed with the installers or `cargo install`, is found as before).
- The first time Sorcerer Tools starts, it sets `sorcerer.<tool>.enabled` to `on` in your user settings
  for each tool whose old extension is installed (a value you set already is left alone), so a
  tool you used keeps running and offers its program if none is found. This happens once.
- An old extension that has not yet updated still runs its tool. Sorcerer Tools then leaves that
  tool alone (VS Code refuses a command registered twice), and says so with a warning:
  `Sorcerer: the old "Scry" extension is still running; update or uninstall it, then reload the
  window, so scry does not run twice.` Its **Uninstall** button removes the old one; update it
  instead and it becomes the empty extension. Reload, and Sorcerer Tools starts the tool. The
  warning shows each time a window opens or reloads until the old extension is gone. Meanwhile a
  key new in Sorcerer Tools for that tool (such as `ctrl+m m` for spellbook) says to update or
  uninstall the old extension. The other tools start as usual.

**Moving from Sorcerer 0.17.0.** 0.17.0 shipped the one extension as **Sorcerer**
(`sorcererdev.sorcerer`), on Open VSX only: the Marketplace refused the name, which another
publisher holds. From 0.17.1 it is **Sorcerer Tools** (`sorcererdev.sorcerer-tools`) on both.

- On Open VSX (VSCodium, Cursor and other forks), `sorcererdev.sorcerer` updates to an empty
  extension, *Sorcerer (moved to Sorcerer Tools)*, which runs nothing and installs Sorcerer
  Tools, as the four old ones do. On the Marketplace there was never a `sorcererdev.sorcerer`, so
  there is nothing to move. If you installed 0.17.0 from the `.vsix` of the GitHub release,
  uninstall it and install Sorcerer Tools.
- Your settings, keys and commands are the same: they are `sorcerer.<tool>.…` in both.
- A program Sorcerer 0.17.0 downloaded for you is not used. Each version downloads its own program
  anyway (into `bin/<version>/` of its storage), so this is no more than any update does: with
  `sorcerer.<tool>.enabled` at `on`, Sorcerer Tools offers 0.17.1's download; at `whenInstalled`
  a tool whose program is found nowhere else does not start until you set it to `on` or install
  the program. The old copy stays in VS Code's `globalStorage/sorcererdev.sorcerer/` folder (the
  stub keeps that id installed, so VS Code does not clear it); you can delete that folder.
- While Sorcerer 0.17.0 still runs (before its update and a reload), it holds every key and
  command, so Sorcerer Tools starts none of the four tools and registers nothing, and says so
  once each time a window opens: `Sorcerer: Sorcerer 0.17.0 (sorcererdev.sorcerer) is still
  running; update or uninstall it, then reload the window, so scry, conjure, spellbook and lackey
  do not run twice.` Meanwhile 0.17.0 runs your tools as before.

**Lackey** runs Claude Code (`claude -p`) on your own subscription, so `claude` must be installed
and signed in; install its program with `sorcerer-lackey-installer`, or `cargo install
sorcerer-lackey`. Its keys are `ctrl+m a` (do this), `ctrl+m q` (stop the running task) and the
`ctrl+m l` group; see [Keys](#keys) and [Lackey](lackey.md#in-vs-code).

**Spellbook**'s program installs the same way (`sorcerer-spellbook-installer`, or `cargo install
sorcerer-spellbook`). `ctrl+m g` is **spellbook: Generate…**, `ctrl+m f` **spellbook: Fix
this** (the finding's fix on the cursor's line, else the line's preferred quick fix) and the
`ctrl+m b` group has the rest (check, sync, list holes); see [Keys](#keys) and
[Spellbook](spellbook.md#in-vs-code).

With `sorcerer.scry.enabled` set to `on` and no `scry` in any of those places, it offers (conjure,
spellbook and lackey offer theirs the same way):

> scry 0.1.0 is not installed. Download it (12 MB, from github.com/sorcererdev/sorcerer
> releases)? [Download] [I'll install it myself]

**Download** fetches the release of the extension's own version for your machine (macOS on
Apple silicon or Intel, Linux on x64 or arm64, Windows on x64) and its `.sha256`, checks the
sum, and unpacks `scry` into the extension's own storage (VS Code's `globalStorage` directory
for `sorcererdev.sorcerer-tools`, under `bin/<version>/`); then it starts the server. A sum that does not
match installs nothing and says so. The next extension version offers its own `scry` the same
way and removes the old one. **I'll install it myself** shows the install line for your
platform and stays quiet until the next version. If the release cannot be reached (offline, or
GitHub answers with an error), it says so and asks again the next time VS Code starts. So does
a download that fails or whose sum does not match: nothing was installed, and the offer comes
back on the next start. Closing the offer without an answer also brings it back. A version
with no release at all (a build of your own from main, say) is told the install line once. On a machine the release has no binary for
(Linux on 32-bit ARM, Windows on ARM), it says once to use `cargo install sorcerer-scry`.

Behind a proxy, the download (the size check and the files) uses VS Code's own proxy support on
VS Code 1.96 and later (`http.proxy`, the environment, the system's settings and PAC files,
`http.noProxy`, the system's certificates). On VS Code 1.91 to 1.95 the extension sends it through
`http.proxy` when it is set, else `HTTPS_PROXY` (or `ALL_PROXY`) from the environment VS Code
started in, except for hosts in `NO_PROXY` or `http.noProxy`. A certificate error behind a proxy
is fixed by trusting your company's certificate, not by turning `http.proxyStrictSSL` off; see
[Behind a proxy, or offline](install.md#behind-a-proxy-or-offline).

## Keys

Both editors have the same keys: under `<leader>m` in Neovim and after `ctrl+m` in VS Code
(`ctrl` is Control on macOS too). The ones you use most sit right under the prefix; the rest are
grouped by product, one letter each: `s` scry, `c` conjure, `b` spellbook, `l` lackey. With
which-key installed in Neovim, each group shows under its product's name; in VS Code's Command
Palette each command's category is its product (**scry: Why is this flagged?**).

In VS Code `ctrl+m h` (also `ctrl+m shift+/`, which is `ctrl+m ?` on a US keyboard; `ctrl+m h` is
the one that works on every layout) is **Sorcerer: Show the keys**: a quick pick of every key of
the extension, grouped by tool, each with what it does and, for a key that works in one place only,
where (`in the test results`, `in the generator window` for its `ctrl+s`, `cmd+s` on macOS, as the
list shows it there). Choosing one runs it, except a key that works in one place only, which says where to press it. The key list works while the cursor is in an editor, like the other `ctrl+m` chords. The list is built from the extension's own
table of keys, so it never disagrees with the keys. **Sorcerer: Check the setup** writes to the
`Sorcerer` output channel which program each tool runs, or why it does not (off, not found,
blocked by an old extension), and what `scry doctor`, `conjure doctor`, `spellbook doctor` and
`lackey doctor` print in the folder, for each tool that runs.

| Neovim | VS Code | does | tool |
|---|---|---|---|
| `<leader>ma` | `ctrl+m a` | do this: lackey's offer on the line | lackey |
| `<leader>mf` | `ctrl+m f` | fix this: the line's spellbook fix, else the line's preferred quick fix | spellbook (Neovim: any) |
| `<leader>mg` | `ctrl+m g` | generate…: the generator window (pick a generator, fill its form, read the plan beside it, apply); in VS Code `sorcerer.spellbook.window: false` asks one input at a time | spellbook |
| `<leader>mm` | `ctrl+m m` | the status: where each root's steps stand (Neovim: a buffer; VS Code: the Spellbook status view) | spellbook |
| `<leader>mbn` | `ctrl+m b n` | the next step of the aggregate in this file: what the code lens's first line says, done (needs sorcerer.nvim 0.17 or the 0.17 extension) | spellbook |
| `<leader>mn` | `ctrl+m n` | conjure (do the next step): conjure writes one change here | conjure |
| `<leader>mu` | `ctrl+m u` | undo the last change, whichever tool made it, and say which | conjure, lackey, spellbook |
| `<leader>mw` | `ctrl+m w` | why is this flagged? scry's explanation of the finding | scry |
| `<leader>mq` | `ctrl+m q` | stop the running task | lackey |
| `<leader>msw` | `ctrl+m s w` | why is this flagged? | scry |
| `<leader>msr` | `ctrl+m s r` | review this file now (unsaved changes are saved, which reviews them) | scry |
| `<leader>msx` | `ctrl+m s x` | dismiss the finding, here or everywhere | scry |
| `<leader>msl` | `ctrl+m s l` | list findings (Neovim: the quickfix list; VS Code: Problems) | scry |
| `<leader>msc` | `ctrl+m s c` | show the code the finding cites | scry |
| `<leader>mcn` | `ctrl+m c n` | conjure (do the next step) | conjure |
| `<leader>mct` | `ctrl+m c t` | try the change again with more effort | conjure |
| `<leader>mcu` | `ctrl+m c u` | undo conjure's change on this line | conjure |
| `<leader>mcw` | `ctrl+m c w` | why conjure made this change | conjure |
| `<leader>mbg` | `ctrl+m b g` | generate… | spellbook |
| `<leader>mbf` | `ctrl+m b f` | fix: the line's spellbook fix only | spellbook |
| `<leader>mbk` | `ctrl+m b k` | check (Neovim: this file, into the quickfix list; VS Code: the project, into Problems, since an open file is checked as you type) | spellbook |
| `<leader>mbs` | `ctrl+m b s` | sync regions | spellbook |
| `<leader>mbh` | `ctrl+m b h` | list holes (Neovim: the quickfix list; VS Code: a picker) | spellbook |
| `<leader>mbm` | `ctrl+m b m` | the status, as `<leader>mm` | spellbook |
| `<leader>mbn` | | the next step of the aggregate in this file, as the code lens's first line says it (Neovim only; needs the 0.17 server) | spellbook |
| `<leader>mla` | `ctrl+m l a` | do this; on your answer under lackey's question, send it | lackey |
| `<leader>mlq` | `ctrl+m l q` | stop the task | lackey |
| `<leader>mld` | `ctrl+m l d` | show the diff of the task in this file | lackey |
| `<leader>mlz` | `ctrl+m l z` | undo the task | lackey |
| `<leader>mlj` | `ctrl+m l j` | the task's journal | lackey |
| `<leader>mlo` | `ctrl+m l o` | open the answer: the note Jev placed an answer in, beside your code | lackey |
| `<leader>mlx` | `ctrl+m l x` | dismiss lackey's answer or verdict on the line | lackey |
| `<leader>mlr` | `ctrl+m l r` | go to lackey's question, from any line | lackey |
| `<leader>mll` | `ctrl+m l l` | label what you wrote: a question, a claim, an instruction, or nothing | lackey |
| `<leader>mlt` | `ctrl+m l t` | the task buffer (Neovim) or the task view (VS Code, in the Sorcerer side bar): the running task (or the last one still marked) with its steps, question, files and journal; save a file, or all of them, from it | lackey |

**A key with nothing to run on the line says why.** In Neovim, `<leader>mn` and `<leader>mcn` on a
file conjure cannot work on (one of no language, fenced or excluded) say `conjure: nothing to do on
this line · conjure works inside a function, on a hole, or where the code does not parse` (the
plugin's wording; the cause is now the file, not the line), and
`<leader>mct`, `<leader>mcu` and `<leader>mcw` on a line with no change of conjure's say
`conjure: no change of conjure's on this line`, where the editor would say only "No code actions
available". Conjure's own no-change message is shown as a warning so it stays on screen.

**Undo the last change** takes back the latest change conjure, lackey or spellbook made in the
editor (each lands its change as an edit of your buffers): conjure's through its own **Undo** on
the change's mark, a lackey task through **Undo this task** on the task's mark, spellbook's with
the editor's own undo in each file it changed (while it is still that file's last edit). It
says whose change it undid, `undo: conjure's last change (a.py:12)`, and with nothing to undo it
says that. Pressed again, it takes back the change before that one, made by the tool before it:
after conjure changed `a.py` and then spellbook `b.py`, the first `ctrl+m u` undoes spellbook's
change, the second conjure's. Each tool keeps only its own latest change, so the second press
never reaches further back in the same tool. In VS Code this is one command,
**sorcerer: Undo the last change** (`sorcerer.undoLast`); a binding of your own to the old ids
(`conjure.keys.undoLast`, `spellbook.undoLast`, `lackey.keys.undoLast`) runs the same.

Change a Neovim key by its name in `setup()` (`keys = { spellbook_check = "bc" }`; the names are
in sorcerer.nvim's README); in VS Code, in Keyboard Shortcuts (search `ctrl+m`). On Windows and
Linux `ctrl+m` alone is VS Code's "Toggle Tab Key Moves Focus"; the chords replace it.

## The four actions

Your editor's code-action menu on a finding's line (Neovim: your code-action key; VS Code: the
lightbulb) offers these; the scry keys run them too (`<leader>mw` / `ctrl+m w` why,
`<leader>msc` / `ctrl+m s c` show code, `<leader>msx` / `ctrl+m s x` dismiss, picking here or
everywhere):

- **scry: Show why**: the finding in full, as `scry why` prints it, opened beside your code
  (it is written to `.sorcerer/state/scry/why-<id>.md`).
- **scry: Show code**: opens the first piece of code it cites, selected. Left out when it
  cites none.
- **scry: Dismiss here**: stops showing this finding. A finding waiting behind the limit of
  three takes its place.
- **scry: Dismiss everywhere**: also keeps the same problem from being raised in any other
  unit of the project.

## What it says unprompted

Four messages, each rare. Everything else goes to the editor's log for the server and to the
run log (`scry log`).

- **The day's budget is spent**, once a local day: `scry: today's budget ($3.00) is spent.
  Reviews resume tomorrow; "scry cost" shows the days.`
- **Scry cannot run** (no `JEV_API_KEY`, no provider), once a session, at the first save
  that had something to review: `scry is not reviewing: <reason>. Run "scry doctor".`
- **The trust question**, once a session (below).
- **A pass was skipped** after its review call, because Jev could not answer one of its
  questions (scry does not judge on a guess): `scry: a pass was skipped: Jev did not answer;
  nothing it found was stored, and its units are sent again at the next save`. When what scry
  asked Jev is larger than Jev can read, even with its long context, the reason names the file
  instead: `the code of a finding in src/schema.rs (its whole unit, or the whole file) is larger
  than Jev can read` (Jev reads the whole function, class or other unit a finding is in, or the
  whole file when the finding is outside every unit, so a very long unit or file reaches it). The status line ends with `skipped, see "scry log"`, and
  the run log holds the review's whole reply.

A review call that fails (a model error, a timeout) ends the status line with `review failed,
see "scry log"` and shows no message.

## Trust

A project whose own files set something that runs code or moves your API key (a provider's
`runner` or `url`, or a grammar of its own in `.sorcerer/languages/`) is not reviewed by the
editor until you trust it, because your editor starts scry by itself in whatever folder you
open. At the first save in such a project the editor asks:

```
scry: this project's config sets
[model.providers.mine] runner = /opt/run
Trust this project?
```

*Trust* puts the project on your trust list and reviews what you saved. *Not now*, or closing
the question, leaves the project alone until your editor starts scry again. An editor that
cannot ask gets `scry is not reviewing: this project's config sets <key>. Run "scry trust" in
this project to allow that.` instead.

`scry trust` trusts the project from a terminal, `scry trust --revoke` stops trusting it, and
`scry doctor`'s `trust` row says where the project stands. [Scry](scry.md#trust) has the rest.
A project that sets none of these needs no trust, and is never asked about.

## What it never does

- Show a message, a count or a badge when there is nothing to say.
- Show a finding before its claim check.
- Review while you type: only a save starts a review.
- Slow or replace hover, go-to-definition or completion: scry adds no hover handler and hears
  only opens and saves.
- Move text in your buffer.
- Show findings for files you have not opened (`scry list` is the whole project).
- Filter findings its own way: the editor shows what `scry` would print.
- Offer a fix, for now.
