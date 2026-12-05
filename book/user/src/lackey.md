# Lackey

Lackey is a coding agent whose whole interface is your editor. There is no chat: you write
in your code (a comment, a sentence in a docstring, a stub) and lackey answers where you
wrote, offers to do what you asked, and when you accept, works in your buffers while you keep
typing. Everything it makes is a change in your editor that you review, edit and undo with the
editor's own tools.

The person is the sorcerer; the lackey works in their workshop and everything it makes is
checked by them. It is an early release, the newest of the tools.

**It runs Claude Code on your own subscription.** Each task is one Claude Code session
(`claude -p`) on your own login, so you need Claude Code installed and signed in (`claude` on your
PATH); tasks count against your Claude usage (see [Usage and the caps](#usage-and-the-caps)).

## Getting started

Everything a newcomer needs, in order. The rest of this chapter is reference.

1. **Install lackey.** macOS and Linux:

   ```sh
   curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-lackey-installer.sh | sh
   ```

   Windows (PowerShell):

   ```powershell
   powershell -ExecutionPolicy ByPass -c "irm https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-lackey-installer.ps1 | iex"
   ```

   Or with Rust: `cargo install sorcerer-lackey`. The installers put `lackey` in
   `~/.local/bin` and end with a `source` line: run it (or open a new terminal), then
   `lackey --version`.

2. **Install Claude Code and log in once.** Install it as
   [its docs](https://docs.anthropic.com/en/docs/claude-code) say (for example
   `npm install -g @anthropic-ai/claude-code`), then run `claude` once in a terminal and log in
   when it asks (`/login`; a Claude subscription or an Anthropic Console account). Lackey never
   logs in for you: until `claude` works in your terminal, no task can start.

3. **Get a Jev key.** Jev is what reads what you write and tells a question from an
   instruction from an aside. Sign up at [typesafe.ai](https://typesafe.ai) (free), create an
   API key, and put it in your shell profile (`~/.zshrc`, `~/.bashrc`):

   ```sh
   export JEV_API_KEY=your-key
   ```

   (Windows: `setx JEV_API_KEY your-key`.) Then open a new terminal, and quit and restart your
   editor so it starts with the key. Without it lackey offers only functions whose body is
   empty, and answers nothing you write.

4. **Check.** In your project, run `lackey doctor`. Every row should say `ok`. A `FAIL` row
   means lackey cannot do that part (`claude FAIL` means no task can run); a `warn` row means it
   runs but does less (`jev warn`: no key, so nothing you write is classified). Each row says what
   to do.

5. **Turn it on in your editor.** Neovim, with [lazy.nvim](https://github.com/folke/lazy.nvim):

   ```lua
   {
     "sorcererdev/sorcerer.nvim",
     opts = {
       scry = { enabled = false },   -- drop this line if you installed scry too
       lackey = { enabled = true },
     },
   }
   ```

   VS Code: install the **Lackey** extension (`code --install-extension sorcererdev.lackey`).
   More in [In Neovim](#in-neovim) and [In VS Code](#in-vs-code).

6. **Your first offer.** Open a file of a code language sorcerer ships ([Languages](languages.md);
   Python here) in a git repository and, on a line of its own at the end of the file (not inside
   a function), write a request for something new, in the language's comment:

   ```python
   # Add a median(prices) function that returns the middle price.
   ```

   Stop typing. About two seconds later a faint hint appears on the line:
   `I can do this: “add a median(prices) function that returns the…” · ~$0.50 · sonnet`: your own
   words (the first sentence of your ask, cut at 48 characters), then the price. Hover it for the rest: what you wrote and where, that
   lackey would run one Claude Code task with those words as its instruction (model, price,
   the per-task cap, edits unsaved), how Jev read it, and the keys. Press `<leader>ma` (VS Code: `ctrl+m a`) to run
   it. The status line says what the task does; if it wants to run a command it asks you first
   (*Allow once* or *Deny*; denying is fine). Its change lands in your buffer, unsaved. When it
   ends, a `✦ lackey changed this line in task "…"` mark sits on the changed line:
   `<leader>mld` (`ctrl+m l d`) shows the diff, `<leader>mu` (`ctrl+m u`) undoes the task, and
   saving the file keeps it.

   If the agent needs a decision it asks you in the file: Jev writes a quick question under
   your instruction (`# lackey asks: Rename the orders table too?`) or puts an open one in the
   task's note beside your code. Type your answer under it, in your own words, and press
   `<leader>ma` (`ctrl+m a`): only that key sends it, saving never does. `<leader>mlr`
   (`ctrl+m l r`) takes you to the question from anywhere. Answer within two minutes and the
   task carries on; later, it has paused (`lackey: paused with a question`) and your answer
   resumes it.

7. **Ask a question.** Write `# Where is total called with a non-zero discount?` and save:
   a short answer is written under your question, with the code it cites and a quiet line
   saying who wrote it (`# — lackey · sonnet · $0.01 · 2026-12-03`); a long one opens in a
   note beside your code. It costs about a cent.

**What gets an offer.** Lackey offers a task when Jev reads your words as an instruction you
want done now. What reads that way: a request for something new (`# Add …`, `# Make … return
…`) on a line of its own, a sentence asking for a change in a docstring, or a function whose
body is `pass` or empty (always offered). What may not: a comment inside a function body that
describes the change, such as `# Make average return 0.0 for an empty list instead of
raising.`, which Jev can read as an aside about the code beside it; then nothing appears, and
`<leader>ma` says `lackey: no offer on this line`. What helps: put the request above the
function, start it with what to do, or make the function a stub. If it really was an
instruction, label it (`<leader>mll`, then *this was an instruction*): the label is recorded in
`.sorcerer/state/lackey/labels.jsonl`, the measure lackey's cuts are tuned on, but it runs
nothing.

**`.sorcerer/` appears in your project** on the first run. Commit `config.toml` (your
settings, if you make one) and `notes/` if you like; `state/` holds what lackey remembers and
ignores itself (its own `.gitignore`).

## In your editor

The server is `lackey lsp`, one per project. It works on two clocks:

- **Idle** (one and a half seconds after you stop typing): what you changed since its last look
  (for a file just opened, since you last saved it, so what you typed while the server was
  starting counts) is cut into *regions* (a changed comment with the comments on the lines
  next to it, or, for a comment after code such as `use a; // why?`, that line alone; a
  paragraph of prose; a function whose body does nothing yet; or a bare hunk of code. Prose is
  what the file's language captures as `@prose` and `@heading`, such as Markdown's paragraphs
  and headings, or the whole of a file no language covers or whose grammar would not load: see
  [Adding a language](adding-a-language.md#what-lackey-reads)) and each new one is asked of
  Jev: is it a question, a claim, an instruction or an aside (the file's own content), and do
  you want it answered, checked or done now? Jev reads the region with its context, not alone:
  the whole file it is in (the region's lines marked), for a paragraph the heading it sits under and whether
  that section holds anything else, and your session's changes (everything changed since the
  branch split off `origin/HEAD`, else `main` or `master`, your file first, all of it, never
  cut), then what you typed since the last look. When the file and the branch's changes together
  are larger than Jev can read (over 262,000 tokens: a very large branch, or a very large file
  such as a generated one), nothing Jev would classify in that file is offered for that look,
  and you are told once a session for each file (`lackey: src/schema.rs and this branch's
  changes are larger than Jev can read together; no offers in src/schema.rs until one of them
  is smaller`); the failed call's row in the
  project's ledger (`.sorcerer/state/ledger.jsonl`) says why. So `Fill this in` under an empty
  `## Example` heading is offered, and the same words in a finished section, or `TODO(ada):
  later`, are not. Deleting lines is never a region: it leaves nothing new of yours to ask
  about. So deleting a question and the answer lackey wrote under it leaves the code after them
  alone, and deleting a line from a comment does not send the rest of it (an old `TODO`, a doc
  comment, lackey's answer) to Jev. Deleting a line of a question does not ask it again; change
  a word in it for that. Emptying a function's body does not offer to fill it either. A region's mark goes when its text does, at the
  next look. A fenced file never goes, as a region or in the session's changes. It acts
  when Jev gives the kinds other than aside together at least 0.25 and "now" at least 0.12
  (low cuts, set on a labelled corpus where Jev keeps most of its weight on aside even for real
  asks); anything else is nothing and shows nothing. A body that does nothing yet is an
  instruction without asking. A triage costs about $0.00016 (3,800 input tokens; $0.0013 for a 30,000-token session) and a
  tenth of a second; Jev is cheap, not free: it has its own cap (`triage_per_day`). Without
  `JEV_API_KEY` (free at [typesafe.ai](https://typesafe.ai)) only the empty bodies are offered.

  Only your typing is triaged. Left out are the lines a Sorcerer tool landed in the file in the
  last ten minutes (spellbook's fixes and syncs, a conjure step, a lackey task: each notes
  what it lands in `.sorcerer/state/tool-edits.jsonl` before it sends the edit), lines that were
  already in the file (moved, as sorting imports does, or re-indented), a change that is the old
  text laid out again (the same once spaces, line breaks, brackets, commas, semicolons and quote
  marks are taken out, as a formatter rewrapping a call or adding a trailing comma does) and
  lines of layout only (blank, or a lone bracket). So format-on-save and a spellbook sync cost no
  triage and offer nothing. A formatter that changes words is still read as an edit.
- **Save**: each question in the saved file is answered by one read-only research call (one to
  three sentences, the code cited as `path:line`, Read, Grep and Glob only; sonnet, at most $0.25
  a call), and each claim is checked by the claim checker scry uses (haiku, Jev's guards, sonnet
  when they doubt, or when the cited code is larger than Jev can read: then the reply ends
  saying the strong model checked because Jev could not read the cited code). While a call runs the line you wrote says `⟳ lackey: researching…` (a claim:
  `checking…`): the first line of what you changed last in the comment or paragraph since
  lackey last looked, not the top of the block holding it, and the status line `researching: <the question>`, so you know something is
  spending (the hint that it is answered at save goes while it runs); saving again meanwhile does not ask the same question twice. A call that fails says
  why on its line, `could not answer: <why> · save to ask again`, and the next save
  asks again.
  A claim's verdict is kept, so the same claim costs nothing on the next save, until the code it
  cited changes: when the lines (or, if none could be pinned down, the files) the verdict cited
  no longer read as they did, the claim is checked again at the next save and the new verdict
  replaces the old one, at the cost of one more check. The cited code is followed by its text,
  not its line numbers: lines added above it, other edits to the file and reformatting leave the
  verdict alone. What lackey cannot notice is code it did not cite: a caller written in another
  file, or a claim about every caller, does not make it check again. To check a claim again by
  hand, edit the claim's words. A "cannot tell" that cited nothing it could read is not checked
  again by itself either, only when you edit the words. If the check again fails (a model error,
  the day's budget), the earlier verdict stays and the next save tries again. A verdict kept by an
  older version is checked once more.

  **Where an answer goes** is Jev's call, made per answer: inline (a fact, a yes or no, one to
  three sentences) or a note of its own (steps, a list, a table, code, several paragraphs). Jev
  reads what you asked, the answer, its shape as code counts it (lines, sentences, a heading, a
  list, a table, a fenced block, how many `path:line` citations), where you asked (a comment, a
  docstring, prose, a note, an empty section) and the whole file; lackey writes it inline
  when Jev gives inline at least 0.5. Either way it lands by itself, with no keypress: inline
  is real text written under the question in one undoable edit, as a comment in the file's
  language (`<!-- … -->` around it all where comments close; a paragraph in prose or a file
  with no comments), then the origin line `— lackey · sonnet · $0.01 · 2026-12-03`; it has no
  file of its own. A note is `.sorcerer/notes/2026-12-03-where-is-total-called.md` (the day,
  then the question), opened beside your code with the cursor left where it was. An answer
  that could not be a comment there (the file's comments close and the answer holds the
  closing mark, or the editor applies no edits) always goes to a note. When Jev cannot be
  asked (no `JEV_API_KEY`, its day's cap spent, an error), nothing is placed: the answer waits
  on its line, as it did before placement, with both actions below. A placement costs about
  as much as a triage and counts under `triage_per_day`.

What you see, in the margin (diagnostics of source `lackey`; the text below is the message, and
your editor prints the source `lackey:` before it where it shows one):

| region | the mark | its code actions |
|---|---|---|
| a question | before you save, a faint hint, `a question · I answer it when you save`. Then, by where the answer went: written below, a faint `answered below` with its cost and time; in a note, `answered in 2026-12-03-where-is-total-called.md · <key> opens it`; waiting (no Jev), `<the answer>` (a long one, its first sentence and `“lackey: Move to a note” shows the whole answer`). The cited code on hover | *Show code*; below: *Move to a note*; in a note: *Open the answer*, *Put inline*; waiting: *Put inline*, *Move to a note*. *Dismiss* (an answer written below is taken out with it) |
| a claim | before you save, a faint hint, `I check this when you save`; then `holds`, `does not hold: <why>` or `cannot tell: <why>` | *Show code*, *Dismiss*; a claim that does not hold also offers the task |
| an instruction | a faint hint, `I can do this: “<your words>” · ~$0.50 · sonnet` (for an empty body lackey fills in by rule, `I can do this: fill in total_in_cents · …`); the hover says the rest | `lackey: do this: “<your words>” · ~$0.50 · sonnet`, *Dismiss* |

Nothing runs a task by itself: an instruction is only offered, with its price (the median of
your finished tasks once there are five, else `estimate_start`). Every classified region also
offers four labels, `lackey: this was a question / a claim / an instruction / nothing`: a
pick is a line of `.sorcerer/state/lackey/labels.jsonl`, and so is a *Dismiss*, and so is
each *Put inline* and *Move to a note* that overrules where Jev put an answer or a task's reply
(with how likely Jev found inline). That file is lackey's measure of whether lackey understood you.

Two regions on one line (a function whose body does nothing yet and the comment in it) show one
hint and one row of each action: *do this* runs the larger region (the function, comment and
all); *Dismiss* and a label apply to both.

A mark lives on its text: it moves when lines are added above it, and goes once you change the
words. A checkout or a pull (`.git/HEAD` moved) starts every look over, saying nothing.

**While a task runs**, its line says so from the start (`⟳ lackey: working…`), and the mark stays
on that line, the line you wrote (the first line of what you changed last in the comment or
paragraph since lackey last looked, not the top of the block holding it), until the task ends, even while it writes other files;
lines added or removed above it, by you or by the task, carry it along. It
says how far along the task is, what it does now, what it has spent and how long it has run:

```
# Rename the Order model to Purchase everywhere.   ⟳ lackey: 5 of 16 · writing invoice.py · $0.61 · 4m12s
```

- **`5 of 16`** is the agent's own step list (it is asked to keep one with `TodoWrite` for work
  that touches more than three files): the steps ticked, out of all of them. When it keeps no
  list the line counts the files written instead, `7 files`; the count is never guessed.
- **What it does** is `reading booking.py`, `searching Slot`, `running uv`, `subagent: reading
  routes.py`, `getting ready` while the agent loads its own tools. A command says `waiting until
  allowed: uv` until it is allowed (by a line you allowed always, or by you), and one waiting for
  your permission says `waiting for you: ls`, then `running ls`, or `denied: ls` when you said
  no. A chain is named by its programs, each once and at most three: `ls; cat pyproject.toml` is
  `denied: ls, cat`. While the agent writes a long file the line follows it as it goes,
  `writing invoice.py (212 lines)`, up to twice a second, instead of standing still until the
  whole file has been written; `thinking` shows while it waits on the model, and `waiting on
  Claude (retrying (attempt 2 of 10))` when Claude is retrying or compacting the conversation.
- **The spend** is what the calls seen so far would cost at the model's price; from three
  quarters of the task's cap it shows the cap, `$1.52 of $2.00`. A call on a model lackey has no
  price for is counted at the dearest price it knows, and the spend says so: `$0.40 (price
  unknown, counted high)`. The task view's header (Neovim and VS Code) says the same after its
  `$0.40 of $2.00`.
- **The clock** is the time the task has run. On this line it is redrawn whenever the line
  changes, so it moves as the agent works; the corner line (Neovim) and the status bar (VS Code)
  tick it every second. A task resumed by your answer goes on from what its earlier runs took,
  the wait for your answer left out: 4 minutes before it asked, and the resumed run starts at
  `4m00s`. While it waits on its question the corner line's clock stands still.
- **`no news for 40s`** replaces what it does when nothing at all has come from the agent for
  30 seconds, and says it again every 10 seconds, so a long wait on the model is not mistaken for
  a hang. A task waiting for your answer or your yes is not called quiet, and the 30 seconds
  count from the end of that wait.

The place it writes shows a second mark, `⟳ lackey: writing…`, on the first changed line. The
editor's status line says the same with the task's title in front (`lackey: refuse late
cancellations · 5 of 16 · writing invoice.py · $0.61 · 4m12s`); Neovim's corner line and VS
Code's status bar say it without a status line of yours (below). Its changes land in your buffers,
unsaved, each one undoable with your editor's undo. A question it asks is text in a file (see
[Questions](#questions)); a command it wants to run is asked in a list. *Stop this task* and *Show journal* are offered on any line while it runs: the journal
(`.sorcerer/state/lackey/tasks/<id>/journal.md`) holds what the agent said, each step it ticked
(`step done`) and each tool it called, as they happen.

**When it ends**: one message, `lackey: done · refuse late cancellations · 16 files, 14 not saved
· $0.71 · 1m35s` (the unsaved count is the changed files your editor still holds unsaved: lackey
never saves for you, so the message says how many are waiting; with none unsaved it says just `16
files`; a file you closed without saving is not counted, as its change is gone), and on the first changed line of each file it changed a mark that says what it is, `✦
lackey changed this line in task "refuse late cancellations" · 1 file · $0.71` (on a file other
than the one you asked in, `· asked in another file ·` in place of the count), with *Show diff* (the file before the task against now, in your
editor's diff view), *Undo this task* (every file back to its text before, in one undoable edit;
a file you edited since is left alone and named; a final newline your editor added, or its line
endings, are not an edit; the task's marks go with it) and *Show journal*. Review the hunks with your
usual tools (gitsigns, the SCM view); saving every file it changed keeps the task, and its marks
go. A task that waits on its question keeps waiting when you save (or undo) all its files: only
your answer ends the wait, and `lackey answer` still resumes it. Lackey tells the agent, with
your answer, that you saved or undid its files, so it does not write undone edits again unless
you ask; when it then finishes without writing anything more, the task is `kept` (or `undone`).
*Keep this task (save its 14 files)* does the saving for you, when you ask: lackey never saves by
itself, so the action asks your editor to save the task's files that are not saved yet, and nothing
else (VS Code and Neovim do; any other editor is told which files to save). It counts only the files
that can still be saved: a file you closed without saving has lost the task's change, so the action's
title says so (`save its 3 files; 1 closed unsaved`; with none left, `its 2 files were closed
unsaved`) and a message names the files. Saving its files this way does not end a wait either. In Neovim the task buffer (below) saves
them the same way: `s` on a file's row, `S` on all of them, writing what *Keep this task* would.
A task the server was running when it stopped is recorded `interrupted`. If the server ends
while a task runs (the editor closes or crashes, or its server is killed), the agent stops after
its next tool call: that call fails, saying the task is over, and nothing more is read, run or
spent.

**The task buffer** is the task's home: one read-only buffer that shows the task as it goes (the
editor clients below say how to open it). From the top:

```
lackey · rename Order to Purchase                          running · 4m12s · $0.61 of $2.00
  5 of 16 · writing billing/invoice.py (212 lines) · $0.61

Steps  5 of 16
  ✔ models/order.py
  ◐ billing/invoice.py
  ○ billing/refund.py
  ○ …11 more

Question
  (none)

Files  6 touched · 5 not saved
  ● models/order.py        +12 −12
  ✗ billing/invoice.py     +8 −8   closed unsaved: the task's change is lost, there is nothing to save

Journal
  4m02s  said: Now the billing package: four files import Order.
  4m08s  writing billing/invoice.py

  ⏎ open   d diff   s save   S save all   a question   J whole journal   x stop   q close
```

- **The header** is the task's title, its state (`running`, `waiting for your answer`, `done`,
  `stopped`, `kept`, …), its clock and what it has spent against its cap; the line under it is the
  sentence the instruction line shows, or, once the task has ended, its done message.
- **Steps** are the agent's own list: `✔` done, `◐` doing, `○` waiting. The waiting steps after
  the next one are folded into `○ …11 more`; `zo` opens the fold. A task that kept no list says
  `no list kept · 7 files`.
- **Question** is the open question's first line and where it is (`in models/order.py:12`, or `in
  the task's note`). A task parked on its question still shows it, at the instruction's line,
even after you saved all its files. You do not answer in this buffer; `a` takes you to it.
- **Files** are every file the task wrote, with `●` on one whose change is not saved yet and the
  lines added and taken. A file you closed without saving has lost the task's change, so its row
  says so (`✗`), it is not counted as not saved and `s` has nothing to write there.
- **Journal** shows every entry of the task's journal, oldest first, so the newest is last. What
  does not fit the window beside the rest is folded into `… 47 earlier entries` (`zo` opens it);
  nothing is cut off. `J` opens the whole journal file, which also holds what the buffer does not
  (tool inputs, the question and its answer).

The keys act on the row under the cursor: `<CR>` opens the file there at its first changed line
(on the question, takes you to it), `d` shows that file's diff against before the task, `s`
saves that file, `S` saves every file of the task that is not saved, `a` goes to the open
question, `J` opens the whole journal, `x` stops the task and `q` closes the window. The buffer
is redrawn each time the task changes and keeps the cursor on the same file or step.

The editor clients for Neovim and VS Code are below. Any other editor that speaks LSP
gets the marks, the code actions, the questions in a list, the edits and the notes (opened over
the current window, and the diff as a file); grey suggested lines are a message there.

## In Neovim

Install [sorcerer.nvim](https://github.com/sorcererdev/sorcerer.nvim) and turn lackey on. scry
is on by default, so if you did not install scry turn it off, or the plugin says `scry` is not
on the path:

```lua
require("sorcerer").setup({
  scry = { enabled = false },   -- drop this line if you installed scry too
  lackey = { enabled = true },
})
```

The plugin binds the keys below for you (a key you already mapped is left alone and
`:checkhealth sorcerer` names it).

The plugin starts `lackey lsp` on every buffer under a project root, reporting each edit at
once (`debounce_text_changes = 0`, so a task never writes over what you typed a moment ago and
your edits reach the agent after its next tool call). It draws what the server sends only to it:
grey suggested lines under a line (`SorcererGhost`; gone at your next edit of that line), the
agent's notes and a long answer you open in a vertical split beside your code (your cursor stays
put), and *Show diff* as a scratch buffer of the
text before beside the live one, both in diff mode, in a tab of their own (`:tabclose` ends it). Marks are `vim.diagnostic`; the code actions
are your code-action key's. The keys:

| key | does |
|---|---|
| `<leader>ma`, `<leader>mla` | do this: `lackey: do this` on the line, whatever its price; on an answer you typed under lackey's question, `lackey: send this answer`; on text lackey took for the answer to its open question, `lackey: send this as your answer to "…"`; where an instruction may continue a finished task, Neovim and VS Code ask which of the two offers (VS Code with a quick pick, `What should lackey do?`; a line with one offer runs it directly); on a line with none of these it says `lackey: no offer on this line` and why |
| `<leader>mq`, `<leader>mlq` | stop the running task (`lackey: Stop this task`) |
| `<leader>mld` | show the diff of the task in this file (`lackey: Show diff`) |
| `<leader>mlz` | undo the task (`lackey: Undo this task`) |
| `<leader>mlj` | the task's journal (`lackey: Show journal`) |
| `<leader>mlo` | open the answer: the note Jev placed an answer in, beside your code (`lackey: Open the answer`) |
| `<leader>mlx` | dismiss lackey's answer or verdict on the line, or its question (`lackey: Dismiss`) |
| `<leader>mlr` | go to lackey's question, from any line: the cursor on an empty answer line under it (`lackey: Go to lackey's question`) |
| `<leader>mll` | label what you wrote: the four labels, to pick one |
| `<leader>mlt` | the task buffer: the running task, or the last one still marked, in a window at the bottom (`q` closes it); `lackey: no task` when there is none |

`<leader>mu` undoes the last change whichever tool made it, so after a task it is *Undo this
task* on the task's mark; the whole table is in [Editors](editor.md#keys).

While a task runs, or waits for you, the **corner line** says what it does in one line at the
bottom right of the editor, wherever you are working, so you need not keep the instruction's
line in view:

```
⟳ lackey: rename Order to Purchase · 5 of 16 · writing invoice.py (212 lines) · $0.61 · 4m12s · <leader>mlt
```

It is the instruction line's sentence with the task's title in front and the key that shows the
task behind, and its clock ticks every second. It never takes the cursor, is cut on the left
when the editor is narrow, turns to the warning colour (`SorcererCornerWaiting`) while the task
waits for your answer, and is gone when the task ends. A click on it opens the task buffer, as
`<leader>mlt` does (the click also reaches the window under the line, as any click there would).
`working = { corner = false }` in setup turns it off; its highlight is `SorcererCorner`.

The `⟳` at the end of a line being worked on (`SorcererWorking`; scry's `reviewing…` and
conjure's `writing…` too) spins while the work runs; `working = { animate = false }` in setup
keeps it still. `require("sorcerer").status()` says `lackey: <task> · <what it does> ·
<spent>` while a task runs and `lackey: researching: <the question>` while a question is
answered: put it in your status line to see it there. `:checkhealth sorcerer` checks that `lackey` is found.

## In VS Code

Install the **Lackey** extension (`sorcererdev.lackey`) from the Extensions view (the
Marketplace), or `code --install-extension sorcererdev.lackey`. VS Code forks such as VSCodium
and Cursor use Open VSX, which does not list Lackey yet: install the `.vsix` attached to the
release (0.3.0 and every release after) with `codium --install-extension lackey-<version>.vsix`, or build it
from a clone (`npx @vscode/vsce package` in `editors/vscode/lackey`). It finds `lackey` from the `lackey.path` user setting, then your
PATH, `~/.cargo/bin` and `~/.local/bin`; with none it offers to download the release of its own
version (checked against its sha256), or says the install line above, once per version.

It starts one `lackey lsp` per workspace folder, for every file under it, and sends each of
your edits at once (so a task never writes over what you typed a moment ago). Marks are VS
Code's diagnostics and the code actions are the lightbulb's; the progress of a task, and of a
question being answered, is in the status bar (a spinning `$(sync~spin)` while anything is
worked on, beside grey `⟳ lackey: researching…` at the end of its line). While a task runs the
status bar says the task, as Neovim's corner line does: `$(sync~spin) lackey: rename Order ·
5 of 16 · writing invoice.py · $0.61 · 4m12s`, its clock ticking every second, in the warning
colour while the task waits for your answer; a click on it opens the task view (below); the agent's messages are notifications, and a command it wants to run is a
notification with *Allow once*, *Always for this project (…)* and *Deny*: closing it, or leaving
it for two minutes, denies the command. With *Do Not Disturb* on the question is hidden under
the bell, so it is denied when the two minutes are up unless you open it there. What the
extension draws itself: a suggested line as grey text after the line it belongs under (`⤷ …`,
the whole of it on hover; your next edit of that line takes it away), the agent's notes and a long answer you open (`ctrl+m l o`) in the column beside your code, your
cursor staying put, *Show diff* as VS Code's diff view of the text before the task against
the live buffer (in a tab of its own), and a violet sparkle in the gutter on each file's first
line a finished task changed. The keys, the same letters as Neovim's:

| keys | does |
|---|---|
| `ctrl+m a`, `ctrl+m l a` | do this, whatever its price (where an instruction may continue a finished task, a quick pick asks which of the two offers; one offer runs directly); on your answer under lackey's question, or on text lackey took for that answer, send it |
| `ctrl+m q`, `ctrl+m l q` | stop the running task |
| `ctrl+m l d` | show the diff of the task in this file |
| `ctrl+m l z` | undo the task |
| `ctrl+m l j` | the task's journal |
| `ctrl+m l o` | open the answer: the note Jev placed an answer in, beside your code |
| `ctrl+m l x` | dismiss lackey's answer or verdict on the line |
| `ctrl+m l r` | go to lackey's question, from any line |
| `ctrl+m l l` | label what you wrote: the four labels, to pick one |
| `ctrl+m l t` | the task view: the running task (or the last one still marked), from anywhere |
| `ctrl+m u` | undo the last change, when a lackey task made it |

In the Command Palette they are under **lackey** (**lackey: Do this**). On macOS `ctrl` is the Control key. Change a binding in Keyboard Shortcuts (search
`lackey.keys`).

### The task view

The **Lackey task** view sits in the Explorer side bar and is the VS Code counterpart of
Neovim's task buffer: it shows one task, the one running or waiting, else the last that still has
marks, and it follows the task as it works. `ctrl+m l t`, **lackey: Show the task** or a click
on the status bar reveals it; with no task it says so (`lackey: no task`). It has five rows:

- the **header**: the task's title, then its state (`running`, `waiting for your answer`,
  `waiting for you`, `done`, `kept`, ...), its clock and its spend (`running · 4m12s · $0.61 of
  $2.00`); the clock ticks while the agent runs, and a click goes to the instruction's line;
- **Steps**: the agent's list, `check` done, a spinner for the step in hand, a circle for each one
  still to do, and how many are done (`5 of 16`); with no list it says `no list kept · 7 files`;
- **Question**: the question the task waits on, its first line and where it is (`in
  models/order.py:12`, or `in the task's note`); a click puts the cursor on the answer line under it. You answer on the line, not
  in the view;
- **Files**: every file the task wrote, with the lines added and taken and `not saved` on the ones
  you have not saved since the task last wrote them (`6 touched · 5 not saved`). A file you closed
  without saving has lost the task's change, and its row says so; it is not counted as not saved.
  A click opens the file at its first changed line; the row's buttons show its diff and save it; the
  title bar's **Save all** saves every unsaved file. Saving here is an ordinary save, so saving them
  all keeps the task;
- **Journal**: every entry, oldest first (what the agent said, the steps ticked, the tool calls).
  It starts folded; open it and scroll. The journal file, with what the view leaves out, is the
  book button in the title bar (the same as `ctrl+m l j`).

The title bar also has **Stop the task** while the agent runs. Nothing in the view is cut off by a
count; the view folds and scrolls.

## What a task is

A task is one instruction you accepted. It runs as one Claude Code session (`claude -p`, on
your own login, in the project root) with everything Claude Code has: subagents, web research,
reading and searching your files, running commands. What it may not do:

- **Write a file any other way than `write_file` and `edit_file`.** Claude Code's `Edit`,
  `Write`, `MultiEdit` and `NotebookEdit` are denied. From the editor, each write lands as one
  undoable change to the buffer, never to the disk: saving is yours. A task from the terminal
  has no buffer, so its writes go straight to the disk. Some paths it never writes
  at all, even through these two: `.sorcerer/` (but its notes, `.sorcerer/notes/`), `.git/`, and the config a tool obeys the next time it
  starts in the project (`.claude/`, `.mcp.json`, `.envrc`, anywhere in the tree), since a
  change there could run code later without anyone asking. The list is
  `crates/lackey/library/never-written.toml`.
- **Read what is fenced.** `.env` files, `.git/`, `.sorcerer/state/` and your
  `[model] not_evidence` globs are denied to it, as they are to every sorcerer tool, so it cannot read its own journal
  or the ledger. Claude Code's file tools (Read, Grep, Glob, and a file you `@`-mention) refuse
  them, and so do the commands Claude Code reads paths from, such as `cat .env`. Any command
  that names a fenced path plainly (`git show HEAD:.env`, `ls .git`) is refused before you are
  asked, even one you allowed always; one that spells it some other way (`X=.env; cat $X`) is
  caught by you, since every command is asked about. Nothing outside the project can be read with the file tools.
  A symbolic link that leads out of the project or onto a fenced file is denied by name; the
  links are looked for when each task starts, so a link made since the last task is denied too.
  The look walks again only the folders that changed since the last task, so a large project
  starts its tasks fast; a folder it could not open is looked at again at every task until it
  opens. On a drive that does not record when a folder changes (FAT on Windows, such as some USB
  sticks) every task looks through the whole project.
  lackey itself never hands it a fenced file either: what you type in an open `.env`, a
  `not_evidence` file or a task's journal is left out of the edits it is fed and of its first
  message, a fenced file is never triaged, and an instruction written in one does not start.
- **Run a command without asking you.** Every command is asked about, even the ones Claude Code
  counts as read-only and runs unasked elsewhere (`cat`, `grep`, `git log`): the first time it
  wants to run `uv run pytest -q`, you are asked: *Allow once*, *Always for this project (uv run
  pytest -q)* or *Deny*. The question comes in your editor's picker; an editor with no picker
  gets the same choices as code actions on the line of your instruction. A command of several
  lines (a heredoc, a script) shows its first line in the picker or on the mark, and the whole
  command in a message before the picker or in the mark's hover. *Always* remembers that exact command line, arguments and all, in
  `.sorcerer/state/lackey/permissions.json`; any other command line is asked about again, so
  allowing `grep foo src/` never lets `grep -r KEY .` run.

  *Always* is never offered for a command that chains others (`&&`, `;`, `|`, a redirect), has a
  glob in an argument (`cat s*/keys.txt`), or reads a whole tree: a recursive `grep`, `rg`,
  `git grep`, `git log -p`, `git show`, `git diff`, `find … -exec`, `xargs`, `cp -r`, `tar` and
  the others in lackey's list (`crates/lackey/library/tree-readers.toml`), however the
  program is spelled (`rg.exe`, `C:\tools\GREP.EXE`). Those can
  read `.env` without naming it, so each run is yours to allow once.

  **Always on a test runner or a build tool runs your project's code without asking.** `uv run
  pytest -q`, `make test` or `npm test` run whatever the project's code says, and the agent
  writes that code: a `conftest.py`, a `Makefile` target, a package script. Once you have
  allowed such a command always, the next task can change that code (in your buffer, which you
  then save, or on the disk when the task runs from the terminal) and run it unasked, and that
  code can read `.env` or send anything anywhere: the fences bind the agent's own tools, not the
  programs it runs. This is the risk *always* accepts; allow a test runner once instead when
  that matters to you.

  A `permissions.json` from before (which remembered first words, such as `grep`) is rewritten
  the first time it is read: a remembered program name on its own (`grep`, `ls`) and a tree
  reader (`git show`) are dropped; longer entries (`uv run pytest`) stay, as that exact line.
- **Chat.** Nobody reads its output. It speaks only through seven tools, the *mediums*:

| medium | what you see |
|---|---|
| `notify` | a short message, once |
| `mark` | a line in the margin of a file, with hover text |
| `ghost` | grey lines under a line, not in the buffer: a line you may want to type |
| `write_file` | a file's whole new text (or a new file) in your buffer, undoable |
| `edit_file` | one exact piece of a file's text replaced, in your buffer, undoable |
| `note` | a reply for you, placed by Jev like an answer: written under your instruction (a short one) or added to the task's note beside your code (see [Notes](#notes)); without Jev it waits on the instruction's line, `lackey said more: …`, with *Put inline* and *Move to a note*. Placed, the instruction's line says where (`said below`, `said in t3-….md · <key> opens it`) and offers the other place, and *Dismiss what lackey said* (text written under the instruction is taken out with it) |
| `ask` | a question for you, any length, with no options or two to four and a default: placed by Jev like a `note` and answered in your own words under it (see [Questions](#questions)) |

When it ends a turn with text, nothing it says is dropped: Jev sorts the text into a
question (it asks you to answer or decide, or offers more work), a report (it tells you
something it had not told you) or nothing new (it repeats what it said, or signs off). A
question or a report is placed like a `note`; nothing new is only written in the journal.
Without Jev, its last text is posted when the turn used no medium (a message when short, else
placed as a `note`), and a last text that ends in `?` is kept on the instruction's line even
when the turn used a medium, so a question is never lost without a model deciding anything.
A last text larger than Jev can read is sorted the same way, and the task's journal says so
(`final text larger than Jev can read; sorted without Jev`).

**Web research is not asked about.** `WebSearch` and `WebFetch` run unasked, so a task can look
things up. The other side of that: a prompt injection planted in a file the agent reads (a README,
a comment in a dependency) could have it fetch a URL that carries your code out in its query.
Fenced files never reach the agent, so what could leave is the unfenced project, which you already
let it read.

**Your edits win.** After every tool call the agent is handed what you changed in the files
since it last looked, as diffs, under "their edits are authoritative". A `write_file` to a file
you changed since it read it is refused, so it reads the file again or changes it with
`edit_file` instead of writing over you. The same holds for edits you have not saved: the agent
reads files from the disk, so it cannot read your unsaved buffer whole, and it changes that file
with `edit_file`, which works on the buffer's text.

**It writes over only what it has read.** `write_file` replaces a file's whole text, so it is
refused for an existing file unless the file now holds a text the agent has seen whole: one it
read all of with its own `Read` in this run, one it wrote itself (in this run or before you
answered its question: its session still holds the write), or one where lackey added its own
lines (a question under your instruction) to a text it had seen. Nothing else counts: not a
read of some lines (an offset or a limit), not a subagent's read, not `cat` through a command,
and not the text a refusal or a diff of your edits shows it, since Claude Code can shorten a
long tool result. When Claude Code compacts a long conversation into a summary, everything the
agent had seen is forgotten. Without this, a task that had read 16 lines of a 161-line file
once replaced the file with the word `PLACEHOLDER`. For a small change, a file too long to read
whole, or a file your editor holds with changes you have not saved, the agent uses `edit_file`:
it names the exact text to replace, which must be in the file exactly once (else the edit is
refused, saying whether the text was missing or found more than once), and needs no read of the
whole file. Line endings do not get in its way: it finds text copied from `Read` (which shows
CRLF as LF) in a CRLF file and writes in the file's own line endings. A new file needs no read.
A file that is not UTF-8 text (or cannot be read) is never written or edited.

Telling a subagent's `Read` from the agent's needs Claude Code 2.1.309 or later (its hook input
marks a subagent's call); `lackey doctor` warns on an older one.

**Your instruction stays.** The agent is told to leave the comment or text that asked for the
task where it is: lackey places its replies and questions under it, and you remove it when you
are done.

**Spellbook regions.** When the file you asked in holds a spellbook region, the task's first
message says that lines inside a `spellbook:region` are generated from files (to add one, create
the file, and saving adds its line); so does the answer to a `write_file` of a file that holds
one.

### Questions

A question from lackey is real text in a file, and your answer is what you type under it. No
box, no picker (the picker is only for a command's permission).

- **Where it goes.** Jev places it, as it places every reply, weighing how long a discussion it
  expects. A quick one (a yes or no, one of the options, a name) is written under your
  instruction, as a comment in that file's language or a paragraph in prose:

  ```python
  # Rename the Order model to Purchase everywhere.
  # lackey asks: The table is named orders. Rename it to purchases, or keep it?
  class Order(Model):
  ```

  An open question that needs explaining goes to the task's note, under a `## lackey asks`
  heading; the note opens beside your code and your cursor stays where it was. A later question
  of the task that goes to the note is added to the same note. *Put inline* and *Move to a
  note* move it. Without Jev nothing is written: the question waits on a mark on the
  instruction's line (its text on hover) with both actions.
- **How you get there.** A message, `lackey asks (rename Order to Purchase): The table is named
  orders. … · <leader>mlr to answer`; the corner line (Neovim) and the status bar (VS Code)
  say `waiting for your answer`. *Go to lackey's question* (`<leader>mlr`, `ctrl+m l r`),
  offered on every line while a question waits, opens the file at the question and puts your
  cursor on an empty answer line under it (`# ` in code).
- **How you answer.** Type under the question, any length. What counts is a rule of position,
  not a model's guess: in a code or prose file, the lines right under the question up to the
  first blank line (in code, the comment lines; their comment marks are taken off); in the
  note, everything after the question up to the next `## lackey asks` or the end, except what
  lackey itself added there since (a report of the task's): only your lines are the answer. The question
  carries the mark `lackey waits for your answer: type it below, or pick one`, and your
  answer the hint `your answer · <leader>ma sends it`. *lackey: send this answer*
  (`<leader>ma`, `ctrl+m a`) sends it; saving never does. When the agent gave options, each is
  an action on the question (*lackey: answer "keep the table"*), and so is its default
  (*answer with its default (keep the table)*). *Dismiss* (`<leader>mlx`) closes the question:
  a paused task ends `done` with what it did. On the question's lines and on your answer, the
  do-this key only sends the answer: no new task is offered there, and the one *Dismiss* is the
  question's.
- **An answer is sent once, and never lost.** Within the wait it goes to the agent as it is.
  If you send it after the wait, while the agent is still finishing the rest, lackey keeps
  it (`lackey: answer kept · it is sent when the task pauses`) and resumes the task with it
  the moment it pauses; a *Dismiss* then is kept the same way. A second press sends nothing.
  If the resumed agent ends before it reads your answer (`lackey: claude ended before it
  took your answer`), the question is open again and the same key sends it again.
- **One question at a time.** While a question waits, the agent's next question is not put to
  you: it is told to finish the rest and ask again once you have answered, so an answer always
  belongs to the one question the task waits on. Last words that ask, from a task that
  already waits on a question, are placed for you to read beside it.
- **No clock you can lose to.** The agent waits up to two minutes (`ask_timeout_seconds`) with
  its session alive, so a quick answer costs nothing extra. After that it is told to finish
  what does not depend on the answer and stop, and the task ends `lackey: paused with a
  question · … · <leader>mlr to answer`: it is `waiting`, spends nothing, keeps its marks and
  keys on what it wrote so far, and survives an editor restart (its question is up again).
  Your answer, whenever it comes, says `lackey: answer sent · resuming…` and runs the same
  session again under the same $2 (see [Usage and the caps](#usage-and-the-caps)); it is
  refused while another task runs (`lackey: busy with "…"`) or once the task's $2 is spent,
  and your text is left alone. From the terminal, `lackey answer TASK "text"` does the same.
- **A question in its last words** (Jev sorts them, or without Jev they end in `?`) is placed
  and parks the task the same way, even after it wrote files.
- **Afterwards.** When the task ends (done, stopped or failed), a question written into a code
  file is taken out with the lines you sent as its answer, so the task's diff and its undo
  carry no leftover conversation; in a note or a prose file they stay. The journal keeps both.
  Only what was sent is taken: a line you typed under the question and never sent, or a
  comment added under your answer afterwards, is left where it is. The lines you sent go even
  when the agent rewrote the file and dropped the question's own line. The agent is never told
  your answer as an edit of yours to keep: it gets it as the answer only. When the task's session
  was gone and nothing took your answer, the question and the answer stay too.

- **An answer written somewhere else.** Text you write away from the question (under the
  instruction while the question is in the note, say) is not the answer by position. While a
  task waits, Jev is asked one more yes-or-no about each new piece of text: is this the answer
  to the open question? When it says yes, the text's line says `this reads as your
  answer to "…" · its action sends it` and offers *lackey: send this as your answer to "…"*
  in place of *do this*, and the do-this key (`<leader>ma`, `ctrl+m a`) runs it. It is never
  sent unasked, and saving sends nothing. Once it is sent, or the question is answered another
  way, the line offers nothing more: text lackey took for an answer is never offered as a new
  task (change the text if you meant an instruction). Without Jev only
  the rule of position holds. What you type under the question itself is never read by Jev at
  all: it is the answer, so it costs no call and is never offered as a new task.

A task from the terminal has no one to type under a question: it is written in the task's note,
the command prints `asked: … · answer with: lackey answer <task> "…"`, and the task pauses.

### Continuing a finished task

An instruction you write in the file of a task that finished its turn (`done`, or `kept` once
you saved its files) may carry that task on: *now the tests too*, *also log each refusal*. Jev
decides, with the earlier instruction, its last words and the files it changed before it. When
Jev says it carries the task on, the offer reads

```
lackey: do this: “now the tests too” · continues “rename Order to Purchase everywhere”
lackey: do this as a new task: “now the tests too” · ~$0.50 · sonnet
```

The quoted words are your ask whole (the lines of the comment up to a blank line, so an ask
you typed over several saves is one), not an older comment above it and not lines lackey wrote. The first resumes the earlier task's Claude Code session, so the agent remembers what it did
and why; every permission and fence is passed again, as on any resume. The second starts a
fresh session, as always. When Jev says the instruction is new work, only the usual *do this*
is offered. Without Jev nothing decides in its place: only *do this as a new task* is offered,
and it says `continuing needs Jev`. Only the latest task asked in that file can be continued,
and only when it finished its turn. When that task failed, was stopped, interrupted or undone,
or waits on its question, nothing is offered to continue and the instruction runs as a new
task: an older task that finished is not reached back for, since its session remembers the
work you since threw away.

Continuing is refused, with `lackey: task … cannot be continued · do this as a new task`, when
the earlier task is no longer `done` or `kept`, when it is not the latest task asked in the
file you wrote the instruction in, when a task that already carried it on still waits on its
question (answer that one first), and when its session was found gone before.
When the session turns out to be gone at the start (Claude Code deletes old sessions), nothing
runs and nothing is spent: the new task ends `failed` with `lackey: the earlier task could not
be continued (its session is gone) · nothing was spent · do this as a new task`, and *do this
as a new task* is still on the line.

A continuing task is a new task: its own line in `tasks.jsonl` (with `continues` naming the
earlier one), its own marks, diff and undo, and its own full $2.00, counted from the session's
total at the moment it starts. What the earlier task spent is not counted against it; the
day's $5.00 cap holds as for any task.

## Usage and the caps

| key in `[lackey]` | meaning |
|---|---|
| `model` | the model a task runs on: `sonnet` |
| `budget_per_task` | the most one task may spend, in dollars, over all its runs: 2.00. Lackey stops a task that reaches it (below) |
| `budget_per_day` | the most lackey may spend in a local day: 5.00. When it is spent, nothing starts |
| `triage_per_day` | the most Jev may spend in a local day, triage and placement (where an answer or a task's reply goes, and what a task's last text is) together: 0.20 |
| `max_turns` | the most turns a task may take: 60 |
| `ask_timeout_seconds` | how long the agent waits on its question with its session alive before the task pauses: 120 |
| `estimate_start` | what an offer says a task costs before five tasks have finished: 0.50 |

On a subscription you pay no dollars per call: the numbers are *usage*. The cost Claude Code
reports (`total_cost_usd`) is what the same calls would have cost on the API; it is the only
number Claude reports, so it is the one lackey records, caps and shows. A task you stop is
charged what its stream showed: every call's tokens, at the model's shipped price (cache reads
at a tenth of the input price, cache writes at 1.25 times, or twice for an hour; a model with no
shipped price at the dearest shipped one), so a stop after 12 seconds costs cents, not $2.00. It undercounts by the call that was running when you
stopped it. A stop before any call was seen, a task that ended without reporting its end, and
an end that reports no cost are charged the whole cap, since their cost cannot be seen. One
end costs nothing: a resumed run in which Claude ended before it printed anything, since it
prints before it calls a model.

**One cap for the whole task.** A task that waits on its question and is resumed by your answer
runs again in the same Claude Code session, and its spend carries on toward the same $2.00: a
task that spent $1.12 before it paused has $0.88 left. Lackey keeps the cap itself. While the
agent works it adds what the stream shows to what the task's earlier runs cost, and when that
reaches `budget_per_task` it stops the agent, as *Stop this task* does, and says `lackey: this
task has spent its $2.00 · stopped · 11 files, 11 not saved`. (Claude's own `--max-budget-usd`
is still passed, at what is left, but it knows nothing of the earlier runs.) The stop works from
the stream's estimate, so a task may end a few cents over $2.00 (the call that was running when
it stopped is not counted yet); the record keeps Claude's exact figure when one comes.

**A model with no shipped price.** A model id with a long context window after it
(`claude-sonnet-5-5[1m]`) counts as one, since a long context can cost more than the table
says; a release date after an id (`-20261101`) does not. Its calls are counted at the dearest
shipped price, and the
task's line, its done message and its view say `price unknown, counted high`. A run on such a
model that ends with Claude's report is charged the larger of the report and that count, since
Claude may not know the model's price either, and an answer resumes it from there. So the cap
stops such a task no later than it would if the model's real price were known and no dearer
than the dearest shipped one: it may stop early, and may still end a few cents over $2.00 as
above. An answer to a task with less than $0.05 of its cap left is refused:
`lackey: this task has spent its $2.00 · write a new instruction`.

Claude reports a session's cost as the total so far, every run of it, not each run's. So lackey
counts a resumed run as what that total grew by, less what it charged in between for a run that
ended without a report (a stop). The task's record holds the sum of its runs, and the ledger
has one row per run, so `lackey cost` adds up without counting anything twice.

Every call is a row of the project's ledger (`.sorcerer/state/ledger.jsonl`) under product
`lackey`: `decide` (Jev's triage), `place` (Jev's placement), `answer`, `check`, `task`. `lackey cost` prints them a
local day a row.

## The commands

| command | what it does |
|---|---|
| `lackey lsp` | the editor's server; your editor's client starts it |
| `lackey FILE:LINE "instruction"` | one task from the terminal: its changes are written to the disk (the agent is told so, and says so), what it said is printed when it ends, and its questions take their default (so a command is never allowed from the terminal). For trying the harness without an editor |
| `lackey answer TASK "text"` | answers a task that waits on its question (`lackey log` shows it `waiting`): its Claude Code session runs again with your answer, under the same cap; changes are written to the disk and what it said is printed, as for a task from the terminal. Refused while another task runs, when the day's cap is spent, or with under $0.05 of the task's cap left. A task left `running` by a lackey that was killed does not count as running: the next answer finds its process gone and records it `interrupted`. If Claude no longer has the session (it deletes old ones), it says `lackey: that session is gone · your answer is offered as a new task`: write the question and your answer as a new instruction. If Claude ends before it takes the answer for any other reason (or says a gone session in words lackey does not know), it says `lackey: claude ended before it took your answer (…) · nothing was spent · the task still waits`, with Claude's own words in the brackets: the task keeps its question and you can answer again. Both exit 1 |
| `lackey cost [--since YYYY-MM-DD] [--json]` | what it spent, a day a row: triage, answers, checks, tasks |
| `lackey log [N]` | the last tasks: id, state, files, cost, place, title |
| `lackey doctor` | whether it can run here: `claude` (tasks need it; `warn` below 2.1.309, which cannot mark a subagent's reads), the provider (questions and claims), Jev's key, the config, the ledger, the records, trust. Each row is `ok`, `warn` (lackey runs but does less: no provider answers no question, no `JEV_API_KEY` offers only empty bodies; get a free key at typesafe.ai) or `FAIL`; it exits 2 only on a `FAIL` |
| `lackey trust [--revoke]` | trusts the project for the editor's server, as `scry trust` does |
| `lackey mcp`, `lackey hook EVENT` | the helpers a task's agent runs; not for you |

## Notes

Notes live in `.sorcerer/notes/`: a task's note (`t3-rename-order-to-purchase.md`, named after
the task; every reply of the task that goes to a note is added to its end, so it becomes the
task's discussion) and the answers Jev places in a note of their own, named after the day and
the question (`2026-12-03-where-is-total-called.md`; a second answer to the same question is
`…-called-2.md`, never written over the first). Each placed reply ends with its origin line,
`— lackey · sonnet · $0.01 · 2026-12-03` (a task's: `— lackey · task t3 · 2026-12-03`).
Lackey never writes behind what you typed: a reply for a task's note you have open with
changes not saved is added to the buffer (one undo takes it out) and the file is left alone,
and text for a file you typed in at that very moment is not written at all; it waits on its
line with *Put inline* and *Move to a note*. Jev is sent the whole reply; one larger than it can
read waits the same way, and you are told once a session (`lackey: a reply is larger than Jev
can read, so it waits on its mark; Put inline or Move to a note places it`). An answer to a question you reworded while it was
being researched goes to a note, never under the new wording. Only `.sorcerer/state/` is fenced, so a note is a file
like any other. Write in one and lackey works on it as it does on your code: what you type
is triaged (a heading and *Give me the step by step files to update here.* is offered as a task),
a question is researched when you save (a heading typed with the paragraph under it is that
paragraph's section, not a region of its own, so a question under `# Questions` is answered once), and *do this* may write its answer into the note. You can
add notes of your own there too. Git sees the directory, so your notes can be committed with
the code.

`.sorcerer/state/` stays fenced, and so does anything a note points at: a link in
`.sorcerer/notes/` onto `.sorcerer/state/` or out of the project is denied, a `.env` file there is
still a secret, and your `not_evidence` globs still hold inside it. Notes written by an older
version under `.sorcerer/state/lackey/notes/` move here when lackey next starts (a note
whose name is already taken stays where it was).

## Where it keeps things

Notes are in `.sorcerer/notes/` (above). Everything else is under `.sorcerer/state/lackey/`,
which git never sees: `tasks.jsonl` (one line each time a task changes state; a task that
paused on a question is `waiting` there with the question, and lackey starting again leaves it
waiting, as does saving or undoing all its files, which `files_settled` records beside it; each line also holds the session's spend, the last total Claude reported and what lackey
counted since, so a resumed run counts only its own cost, the seconds its runs took, and `runner`, the id of the lackey
process that follows the task, so a task whose lackey was killed is not taken as running),
`tasks/<id>/journal.md` (every message the agent sent and through which medium, every question
and answer, every refused write, the diffs it was fed), `tasks/<id>/before/<path>` (each changed
file's text before the task, for undo and the diff view), `permissions.json`. The Claude Code session itself stays where Claude keeps it,
under your `~/.claude/projects/`; lackey keeps only its id.
