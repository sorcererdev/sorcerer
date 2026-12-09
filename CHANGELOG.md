# Changelog

## Unreleased

Docs for newcomers: what you need before you install (accounts, platforms, Jev), a privacy and data section, upgrade, uninstall and offline notes, a troubleshooting chapter, running scry on your own project, issue forms, a security policy and a fuller CONTRIBUTING.

- **The VS Code extension's download honours your proxy on VS Code 1.91 to 1.95 too.** There the
  extension sends it through `http.proxy`, else `HTTPS_PROXY` / `ALL_PROXY` from the environment,
  minus `NO_PROXY` and `http.noProxy`; before, it went direct. VS Code 1.96 and later proxy it
  themselves, as before.
- **A folder that is no project says what to do:** `no project at <dir>: …; run git init or
  create .sorcerer/ in the project's top folder`.
- **The release page opens with how to install:** the four installer lines for each system, and
  which of its many files you do not need.

## 0.17.1 — 2026-12-07

The VS Code extension is renamed **Sorcerer Tools** (`sorcererdev.sorcerer-tools`).

> **VS Code: the one extension is now Sorcerer Tools (`sorcererdev.sorcerer-tools`).** 0.17.0
> shipped it as Sorcerer (`sorcererdev.sorcerer`), but the Marketplace refused that name: it keeps
> a name for one publisher across all of them, and another publisher holds `sorcerer`. So 0.17.0
> reached Open VSX only, and the Marketplace still has the four old extensions at 0.16.3.
>
> - **Marketplace (VS Code):** updating Scry, Conjure, Spellbook or Lackey installs Sorcerer
>   Tools; each old one becomes an empty extension, *Scry (moved to Sorcerer Tools)* and so on,
>   that runs nothing and can be uninstalled.
> - **Open VSX (VSCodium, Cursor and other forks):** Sorcerer 0.17.0 updates to an empty extension
>   too, *Sorcerer (moved to Sorcerer Tools)*, which installs Sorcerer Tools; so do the four old
>   ones. Installed 0.17.0 from the release's `.vsix`? Uninstall it and install
>   `sorcererdev.sorcerer-tools`.
> - **Nothing else changes:** settings stay `sorcerer.<tool>.…` (and the old names are still read),
>   and keys and command ids are the same. A program Sorcerer 0.17.0 downloaded is not used; as
>   with any update, a tool set to `on` is offered 0.17.1's download. The old copy can be deleted
>   from VS Code's `globalStorage/sorcererdev.sorcerer/` folder.

### VS Code

- **Sorcerer 0.17.0 still running is left alone, and told once in each window.** Until its update
  and a reload it holds every key and command, so Sorcerer Tools starts none of the four tools
  beside it (VS Code refuses a command registered twice) and says, once each time a window opens: `Sorcerer: Sorcerer 0.17.0
  (sorcererdev.sorcerer) is still running; update or uninstall it, then reload the window, so
  scry, conjure, spellbook and lackey do not run twice.` An old tool extension still running now
  says the same (`update or uninstall it`).

## 0.17.0 — 2026-12-06

A root's own line says what to do next, a start says it begins a sequence, and the four VS Code
extensions are now one.

> **VS Code: Scry, Conjure, Spellbook and Lackey are now one extension, Sorcerer
> (`sorcererdev.sorcerer`).** Updating any of the four installs it, so there is nothing to do.
> Each old extension becomes an empty one (*Scry (moved to Sorcerer)* and so on) that runs
> nothing; to remove them, open the Extensions view and uninstall each of the four (Sorcerer
> stays). Settings under the old names (`scry.path`, `spellbook.conjureHoles`, …) still work;
> `sorcerer.<tool>.<key>` wins once it is set. A program an old extension downloaded is not
> carried over, so Sorcerer offers this version's download afresh; there is nothing to migrate.

### spellbook

- **VS Code's Generate window draws a list as a table, tick boxes and tables.** A list input has a
  row for each item, a column for each part and a tick box for each flag, with **Add a row** and
  **Remove**; the cells that do not apply are empty. Tick boxes over a root's items show `new`,
  `left out` or `made`. A tables input shows each table and column name as a text box, with
  **put back** for a renamed one and a menu for each judgement. Each change is one `formEdit`.

- **VS Code does the next step.** `ctrl+m b n` (**spellbook: Next step**), the root's lens and the
  lightbulb's first line run the next step (a generator's form with the root given, a hole or a
  file opened, a check run, a sentence shown); a step you started from there that leaves holes is
  checked once by the save that fills them. The generator pick says where a generator stands in a
  sequence, and a plan's notes (`This starts Aggregate…`) are shown above its files.

- **A code lens over a root says what is next.** In the file of an aggregate the root's line
  carries `Aggregate: 1 of 4 done · next: Persistence` (and a second lens, `steps`). The words
  come from the sequence's names, with no model call. `spellbook.status` gains `next { text, do }`
  for the root shown, and a new command, `spellbook.next [root]`, does it: for an editor with no
  handler of its own, the server shows the command line for a form, opens the file or the hole,
  runs the check (only in a trusted project) or says the sentence. The server asks the editor to
  redraw its lenses after a save, an apply, and when a check starts and ends, only if the editor
  says it takes that request. The lens is drawn in Neovim with sorcerer.nvim 0.17; VS Code draws
  it, and a click does the step, with the 0.17 extension.
- **The lightbulb knows the sequence.** In an aggregate's file the next step comes first, then
  `what I read`, then each step with where it stands (`Aggregate: Service for Workout (step 3 of
  4) · waits for step 2`), then the generators that are in no sequence.
- **A start says it starts a sequence.** `spellbook list` and the generator list say `starts
  Aggregate (4 steps)` or `Aggregate step 2`; a start's plan opens with `This starts Aggregate: 4
  steps. After this: …`, and after the apply `Workout starts Aggregate (4 steps). Next: Domain
  model.` is said.
- **The server edits the form.** A new command, `spellbook.formEdit [generator, given, here,
  edit]`, answers one text box or menu edit with the form, a `given` the editor keeps and sends
  back unread, and `plan_inputs`, what to send to `spellbook.plan`. `spellbook.form`'s reply
  gains the same `given` and `plan_inputs`; its `inputs` argument is unchanged. The server keeps
  nothing between requests. A `given` of another version is refused with a sentence saying to
  open the generator again. This is what VS Code's generator window is built on.
- **`formEdit` edits rows, tick boxes and tables too.** Beside a text or menu edit, an edit can
  set one part or flag of a list's row (`{ input, row, part, text }`, `{ input, row, flag, on
  }`), add or remove a row, tick or untick a box (`{ input, pick, on }`), and rename, put back or
  judge a table's row (`rename`, `put_back`, `judge`). The server writes the comma text: only the
  edited row is rewritten, so an item it could not read survives; a blank row added and not yet
  filled stops nothing and is not sent to the plan; unticking every box sends `""`. A row or box
  past the end, a made box, or text a row cannot hold is answered with a sentence. A `given`
  sent back keeps only the generator's inputs, and an empty Lua table (`[]`) is taken as the
  empty `given`. A tables edit after which the tables would no longer lay out (a name that is
  not snake_case or that another table has, an address no row has) is a stop and is not kept,
  so the tables stay editable; choosing `inline` drops the name given to the value's table; a
  judgement that is neither `inline` nor `table` is a malformed command; put back gives the
  proposed name however often it is pressed, and a rename to the proposed name is a put back.
- **A hole is found again in a file now shorter than its recorded line**, instead of reading as
  filled while its placeholder is still there, and two holes with the same placeholder found on
  one line no longer count as two. A generation that inserts a hole into a file where a hole of
  that name is still open keeps the earlier one listed, on its moved line when the insert lands
  above it, and a generation applied, discarded and applied again lists its holes once. A damaged `holes.json` with a line 0 no longer stops a debug
  build.

### VS Code

- **The generator window.** `ctrl+m g` (**spellbook: Generate…**) opens a **Generate** tab: the
  project's generators (the ones applied lately in this workspace first, narrowed as you type),
  then the generator's form, one row per input with its help or problem under it, and the plan
  beside it, made again 250 ms after each change. A click on a planned file shows it beside;
  **Apply** or `ctrl+s` (`cmd+s`) writes; a plan that stopped or expired (spellbook keeps one ten
  minutes) is made again by **Make the plan again**; `Esc` closes (an apply already out still
  finishes, holes and all). A status step's `Enter` opens it on that
  generator with the root given.
  `sorcerer.spellbook.window: false`, or a spellbook older than 0.17, gives the one-question-at-
  a-time prompts back; a fix and a sync keep them.
- **The status view.** A **Spellbook status** view in a new **Sorcerer** side bar (the activity
  bar icon; lackey's **Lackey task** view moved there from the Explorer, and can be dragged back)
  shows where a root's steps stand, as sorcerer.nvim's status buffer does: the steps with their
  files, notes and holes, and a failed check's last lines. `ctrl+m m` (or `ctrl+m b m`) shows it;
  a click or `Enter` opens the step's form, file or hole, `r` checks the selected step, `s` switches the
  root, `n` starts a new root and `Shift+R` asks again. The single-letter keys act only while the
  view has the focus (not in its find box), and then win over the tree's type-to-find. It asks again after a save, an
  apply, and a check. The view, and lackey's, are shown only while their tool runs in the window.
- **`ctrl+m` in the integrated terminal is the shell's Enter again.** `ctrl+m l t` (lackey's task
  view) had no condition, so with VS Code's `terminal.integrated.allowChords` (on by default) the
  terminal took `ctrl+m` as the start of a chord; it and the new `ctrl+m m` now work anywhere but
  the terminal.
- **One extension, Sorcerer (`sorcererdev.sorcerer`), in place of four.** Scry, Conjure,
  Spellbook and Lackey are one extension now, on the Marketplace and on Open VSX. The four old
  ones update to empty extensions that depend on Sorcerer, so it is installed with them; they run
  nothing, and uninstalling one keeps Sorcerer. Every
  command id and key is kept. Settings move to `sorcerer.<tool>.<key>` (`scry.path` is
  `sorcerer.scry.path`); the old names are still read while the new one is unset, until 0.19.
  `sorcerer.<tool>.enabled` says which tools run: `whenInstalled` (the default: each tool whose
  program is found), `on` (also offers the download) or `off`; a key or command of a tool that
  is not running says why, and how to turn it on. The first start sets `on` for each
  tool whose old extension was installed. A program an old extension downloaded is not carried
  over, so the first start offers this version's download again. An old extension that has not updated yet keeps its
  tool from starting in Sorcerer, with a warning (each time a window opens, until it is gone) and an
  **Uninstall** button. `ctrl+m u` is one chord: it undoes the latest change of any tool, and
  pressed again the change of the tool before. The release attaches `sorcerer-<version>.vsix`,
  and CI uploads it as the `sorcerer-vsix` artifact.
- **Scry's findings are drawn.** A gutter icon by kind (bug, assumption, convention, design; a
  small grey dot when stale, whatever the kind) and the finding's first sentence after the line, in the theme's colour;
  a spellbook rule finding has a `≡` in the gutter. `sorcerer.scry.signs` and
  `sorcerer.scry.text` switch them (turn the text off when Error Lens shows findings too).
- **The key list.** **Sorcerer: Show the keys** (`ctrl+m h`, `ctrl+m shift+/`) lists every key
  by tool. **Sorcerer: Check the setup** shows each tool's program and its `doctor` in the
  `Sorcerer` output channel.
- **Keys in the test results.** The results' last line lists keys, and they work there: `enter`,
  `r`, `f`, `x`, `q`, with buttons in the title bar.
- **What spellbook read is a document** beside the code, with its problems coloured, instead of a
  message.

## 0.16.3 — 2026-12-05

Fixes from the demo dry run: lackey changes only its own files whole, conjure works on any line and follows `conjure:` notes, claims are re-checked when their code changes.

### lackey

- **lackey rewrites only its own files.** A task's `write_file` makes a new file or rewrites
  one that still holds the task's own last write (also across a resume; a compaction forgets
  them); every other existing file is changed with the new `edit_file` tool, which replaces one
  exact piece of a file (CRLF files included). A task had replaced a 161-line file with
  `PLACEHOLDER` after reading 16 of its lines. A file that is not UTF-8 text is never written,
  and a task from the terminal is told its write is saved to the disk, not left unsaved in an
  editor.
- **lackey checks a claim again when the code it cited changes.** A verdict used to be kept for the claim's words for good, so writing the missing caller left "does not hold" showing at no cost; it now remembers the cited lines (or files) and re-checks on the next save once they differ, replacing the old verdict (a failed re-check keeps it). Claims whose verdict an older version kept are checked once more on the next save.

### conjure

- **conjure works on any line.** *Conjure here* is now offered on every line of a project file in a known language (an HTML hole in Neovim was missing it), and `conjure FILE:LINE` works outside a function: the line, or the selected lines, is the place, and the writer is told to change only around it. Files matching `[conjure] exclude` are not offered it.
- **conjure follows a `conjure:` note.** The writer is now shown the notes in the function as the person's request, so it does what the note asks (a bug seen on the way may be reported, but the step taken is the asked one), and the note comes out of its file even when only a test file changes. Before, the note was only deleted afterwards.

### Templates

- A SQL hole whose instruction holds an apostrophe ("a person's data") no longer breaks the placeholder: templates have a `quote_doubled` filter, and `spellbook fix` no longer cuts a replaced line's hole text at 60 characters.

## 0.16.2 — 2026-12-05

Tests run from the editor and the command line, and lackey's offer says what it will do.

> **After upgrading, run `spellbook trust` once in every project whose sequences have checks or
> that sets `[test]`.** Until you do, the editor runs no check and no test there: the status says
> the check is not trusted, and `spellbook doctor`'s `trust` row says the commands changed since
> `spellbook trust`.

### Tests

- **Tests in the editor and on the command line.** `spellbook test FILE:LINE` runs the tests for
  the code there (the tests in its test file that call it), `spellbook test FILE` a file's,
  `--last` and `--failed` again, and `spellbook tests-for` says where they are; the results are
  drawn the same way in the terminal, in Neovim (`<leader>mt`, `mT`, `mj`, `mr`) and in VS Code
  (`ctrl+m t`, `ctrl+m shift+t`, `ctrl+m j`, `ctrl+m r`), and failures are diagnostics. Where tests
  live, what a test is and how the runner is called come from the language's `[test]` table and a
  `queries/tests.scm`, which a pack or your project writes (none ships). The editor runs them only
  after `spellbook trust`, which now lists every `[test]` setting.
- **sorcerer.nvim v0.16.2** draws test runs: the `spellbook://tests` buffer, the keys above and
  `:Spellbook test [here|file|all|last|failed|stop|results|quickfix]`.

### Trust

- **What the editor may run is recorded in a form where no argument can be read as the next
  command.** Before, a check's arguments could be rearranged into another check without the
  project asking for trust again. This is why `spellbook trust` must be run once more (above).
  Nothing else changes.

### lackey

- **lackey's offer says what it will do.** The hint and the *do this* action quote your own words
  (`I can do this: “refuse cancellations less than two hours before…” · ~$0.50 · sonnet`, and
  `fill in total_in_cents` for an empty body), from the lines you just wrote rather than the whole
  comment block; the hover says what you wrote and where, that one Claude Code task would run with
  those words (model, price, per-task cap, edits unsaved), how Jev read it and the keys. Titles
  keep starting `lackey: do this`.

## 0.16.1 — 2026-12-05

Lackey's marks read once and sit on the line you wrote, deleting lines no longer triggers lackey,
and Dart calls are named as written.

### lackey

- **lackey's marks no longer read `lackey: lackey: …`.** An editor prints a mark's source
  (`lackey`) before its message, and the message began with `lackey: ` as well; the message now
  leaves it out (`I can do this · ~$0.50 · sonnet`).
- **lackey's working mark is on the line you wrote.** `⟳ lackey: researching…` and `working…` go
  on the question or instruction line you last changed, not on the first line of the comment block
  or paragraph holding it, which could sit above the window or past its edge.
- **Deleting lines is never triaged.** Deleting a question and lackey's answer under it was
  triaged as a change to the untouched line that followed, so an offer could show there and look
  as if the old mark had slid onto the code; deleting a line from a comment re-sent the rest of the
  comment to Jev. A deletion now makes no region, so clearing a function's body no longer makes it
  a stub to fill.
- **sorcerer.nvim v0.16.1**: Neovim shows the source of lackey's marks (`lackey: …`) inline, in
  virtual lines and in the float, unless your config already sets `source` or turns that display
  off.

### Calls

- **Dart calls are named by their callee as written.** `call repo.save` and `call save` both find
  `repo.save(a, b)` (was `call save` only), and conjure's rules-retry check names the call
  `repo.save` (was `save`).
- **A call written over several lines, with comments between them, is found and named as it
  reads on one line** (`repo\n    // keep\n    .save(x)` is `repo.save`), in every language:
  spellbook's `call` anchors and conjure's retry check leave the comments and line breaks out of
  the call's name.

## 0.16.0 — 2026-12-04

Nothing given to a model is cut to a size any more, units take in their signatures and doc
comments, and lackey counts an unpriced model high.

### Nothing given to a model is cut

- **Jev reads whole code, never a window of lines.** Lackey's triage and placement show Jev the
  whole file a region is in (was 20 lines above and 10 below), scry's same-problem and nitpick
  questions the whole unit a finding is in (was 8 lines either side; two findings in one unit
  share one copy), the claim checker's guards see every citation with its whole unit, numbered and
  each once (was the first 3, 12 lines each), and conjure asks about every dropped call or
  definition after a rules retry (was at most 5). Conjure's writer and lackey's agent get every
  open scry finding near the code (was at most 5). A request too large for Jev is said as such,
  naming the file, never cut.
- **The claim checker still gives a verdict when Jev cannot read its guards.** When the cited
  code is larger than Jev can read, sonnet checks the claim, as it does when a guard doubts, and
  scry's run log and lackey's reply say why (was: the check failed).
- **Conjure gives the writer everything, and the researcher says what a page left out.**
  Conjure's and lackey's rules (were cut at 3,000 characters), a hole's guide (one over 32 KB was
  left out), and every related file (were at most 8 imports, 4 beside one and 6 beside in all,
  and a 6,000-token budget) now go whole; a request too large for the model is refused by the
  provider, and the change stops with its message. The researcher's `read`, `grep` and long lines
  still come in pages (400 lines, 100 hits, 200 characters), and each page now says what it left
  out and how to get it (`… 1,241 more lines; read again with start_line 401`).
- **Nothing else given to a model is cut to a size.** Conjure's writer reads all your
  uncommitted changes and every new file's name (was 300 lines and 20 names); the researcher's
  `glob` lists every match (was 200); conjure keeps every drop it leaves for scry until its change
  is undone (was the newest 20).

### Units and languages

- **Haskell, Elm and Dart units take in their signature and doc comment.** A Haskell function's
  unit runs from its haddock and type signature to its first equation; an Elm function's from its
  `{-| … -}` doc comment and type annotation to its body; a Dart function's or method's from its
  `///` doc comment and annotations through its signature to the end of its body (it was the body
  alone). Types take in their doc comments too. Scry sends the signature with the function, a
  change to the signature alone is a change to the unit, and Dart has `parameters in F`. A
  language's queries say this by writing `@function.outer` (or the unit's own capture) on several
  sibling nodes of one match: the user book's *Adding a language* has the rule.
  - The fingerprints of those units change once, so scry findings and lackey notes stored on a
    Haskell, Elm or Dart unit before the upgrade read as stale the first time; nothing else is
    needed.
  - A Dart `=> throw UnimplementedError();` body now reads as a stub, as the block form did.
- **`before function F` lands above the whole function**, in every language: above its
  decorators, attributes, type signature and doc comment. A Python generator or fix that inserted
  `before function f` under `@decorator` now inserts above it.
- **A call's argument list is found wherever it sits in the call.** Kotlin calls take part in
  conjure's retry check and `call repo.save` anchors match them (a trailing lambda no longer hides
  the list). A call with nothing written before its argument list is named by the language's
  `@name` capture.
- **Data classes and Lua names.** A Kotlin data class, a Scala case class and a Java record are
  never stubs (a class declared by its parameters alone is not one either), and Lua units are
  named by their whole name (`Booking.new`, `Booking:close`), not the last word. Lua findings
  stored before the upgrade read as stale once.

### lackey

- **An unpriced model is counted high.** A call on a model with no known price, or on a
  long-context model (an id ending `[1m]`), is counted at the dearest known price, not $0, and a
  run Claude reports as costing less is charged that count. The $2 cap therefore stops the task no
  later than the model's real price would, unless that model is dearer than every known one. The
  task line, the done message and the task view say `(price unknown, counted high)`.
- **Only the latest task in a file can be continued.** When the latest task asked in the file
  failed, was stopped or was undone, a new instruction there runs as a new task; lackey no longer
  reaches back to an older finished task, whose session remembers the work you threw away.
- **VS Code: do this asks which offer.** Where an instruction may continue a finished task,
  `ctrl+m a` shows a quick pick of the two offers (continue it, or a new task), as Neovim does;
  one offer still runs directly.
- **sorcerer.nvim v0.16.0**: the task buffer's header says `(price unknown, counted high)` beside
  the spend while a model the task used has no known price.

## 0.15.0 — 2026-12-04

Fifteen more languages (thirty-one in all), lackey tells you how a long task is going, and Jev reads
a whole session.

### Languages

- **Fifteen languages are shipped.** C, C++, Kotlin, Scala, Swift, Dart, Zig, Ruby, PHP, Lua,
  Elixir, R, Elm, Haskell and OCaml. Each is reviewed by scry, conjured in, and has stubs, rules,
  generators and owned regions, like the languages before it; the user book's *Languages* chapter
  has the table and each language's limits.
  - Files that had no language before (`.c`, `.h`, `.rb`, `.php`, `.kt`, `.swift`, `.lua`, `.R`
    and the rest) now have one. Scry reviews their changed units, lackey offers stubs in them, and
    `spellbook check` and the doctors download their grammar the first time (offline, a `couldn't
    download` row until you are back online). A project that already had its own
    `.sorcerer/languages/<one of these>/` keeps its keys over the shipped ones.
  - `.h` belongs to C; C++ takes `.hpp`, `.hh` and `.hxx`. A C++ project that keeps its headers in
    `.h` files takes `.h` out of C's `files` and adds it to C++'s, in its own
    `.sorcerer/languages/c/language.toml` and `cpp/language.toml` (*When two languages match one
    file*).
  - Grammar pins that are not release tags: Kotlin follows the grammar's main branch (its last
    release, 0.3.8, cannot parse Kotlin 2), Swift uses the tag `0.7.3-with-generated-files`, Dart a
    commit of its master branch. OCaml ships `.ml` only; `.mli` has no language yet. A Haskell
    function written in several equations is one unit per equation.
  - A release now carries 310 grammar files (31 languages, two files each, on five platforms).
    A tool downloads only the grammars your files use, once per version.
- **No shipped language names a test file any more.** Python, Rust, Go, Java, JavaScript,
  TypeScript and TSX lose their `[test]` table: where tests live is each project's choice. A
  project that wants conjure to read its test file writes the table alone in
  `.sorcerer/languages/<language>/language.toml`, for example `[test]` with
  `tests_for = "{= dir =}/{= stem =}_test.py"` (the user book's conjure chapter, *Where your
  tests live*). Until then conjure works from the file and its imports, and `conjure doctor`
  lists the language without `tests`.
- **`conjure doctor` says when a language you use has no test convention.** A new
  `test convention` row names each such language, the file to write
  (`.sorcerer/languages/<name>/language.toml`) and a `[test] tests_for` line to put in it. It
  is a `warn` row (a notice), so doctor still exits 0; languages with no units never get it.
  `Finding`, with its `ok`/`warn`/`FAIL` words, now lives in core and conjure and lackey share it.

### lackey: you can see how a task is going

- **Progress on long tasks.** The mark stays on your instruction line, whatever files the task
  writes. Beside it, lackey says the steps the agent listed (on work over three files), what the
  task has spent (against the cap, once it passes 75%), and a clock. While a file is written the
  line reads `writing gen.py (212 lines)`, and `thinking` while the model is working. After 40
  seconds of silence it says `no news for 40s`, never while it waits for you. *Show journal* is
  offered while a task runs, and the done message counts the files not yet saved
  (`16 files, 14 not saved`).
- **A corner line and a status bar.** In Neovim the task's state sits in a corner line; in VS Code
  it is the status bar (a clock, a warning colour while the task waits for you, a click to the
  instruction line).
- **The task buffer and the task view.** Neovim opens the whole task, with its steps, question,
  files and journal, on `<leader>mlt`. VS Code has a *Lackey task* view in the Explorer (`ctrl+m l t`
  or a click on the status bar) with the same rows and actions to open, diff, save, go to the
  question and stop.
- **Keep this task.** A finished task's mark offers *Keep this task (save its N files)*, which asks
  the editor to save the files the task wrote; lackey never saves by itself. A file you closed
  unsaved is named, not saved.

### lackey: replies, questions and waiting

- **Jev places each reply where it fits.** An answer lands by itself, either under the question (a
  short reply) or in a note of its own beside your code (steps, a list, a table, code, several
  paragraphs), named like `2026-12-03-<question>.md`. Jev decides within the day's triage cap;
  without Jev nothing is placed and the reply waits on your line. *Put inline* and *Move to a
  note* overrule the choice; *Keep this answer* is gone. A task's `note` and its final text are
  placed the same way.
- **Questions are text.** lackey's question is text in a file, of any length, with two to four
  options if it has them. You answer in your own words under it and send it with `<leader>ma`
  (`ctrl+m l r` in VS Code); saving never sends. *Go to lackey's question* finds it from any line.
- **Tasks park and resume.** A task that ends with a question still open is `waiting`. Your answer
  runs its Claude Code session again, with every fence it started with, and so does
  `lackey answer TASK "text"` from the terminal. A waiting task stays waiting when lackey
  restarts.
- **One $2 cap for the whole task.** `budget_per_task` counts every run of a task, and lackey
  stops a task whose spend reaches it.
- **A new instruction can continue a finished task.** Write it under a task that is done or kept
  and Jev decides whether it carries that task on: the offer reads `lackey: do this · continues
  "…"` and runs on the earlier session, with *as a new task* beside it. A continued task gets
  its own $2, counted from where the session stood when it started. Without Jev, only *as a new
  task* is offered. An answer typed under an open question is never offered as a task.

### Jev reads the whole session

- **Nothing is cut.** Triage gives Jev the whole session diff and the whole latest change, with no
  size limit of lackey's own. When a request is over what Jev can read, it is retried once with
  Jev's long context; if that fails too, lackey makes no offer and says plainly that the session is
  larger than Jev can read.

### Fixes

- **A waiting task no longer ends when its files are saved.** Saving a waiting task's files (or
  undoing it) used to end the wait, so your answer could not resume it. It stays waiting.
- **Stale marks and status-line races.** A newer list of marks or a newer status line is never
  overtaken by an older one on its way to the editor, so `writing…` no longer drops while a task
  runs and `thinking` no longer lands over `waiting for you`.
- **Flaky tests.** Four tests that flaked under load or on Windows now wait on what they need;
  `scripts/book-check` no longer refuses one run in five.
- **VS Code test runners take no shell environment.** The conjure, scry, spellbook and lackey
  end-to-end runs drop the model keys and your shell's variables.
- **sorcerer.nvim v0.15.0** brings lackey's task into the editor: a corner line showing how the task is going
  (`<leader>mlt`), a read-only task buffer, `<leader>mlr` to jump to lackey's question (the do key
  also sends an answer), and Keep this task saving the buffers it lists.

## 0.14.1 — 2026-12-03

scry says what each pass found, and sorcerer.nvim shows end-of-line text for every scry finding type.

- **`scry lsp` says what a pass found.** The progress line that closes a pass reads
  `1 finding (convention) in cancel.rs`, `3 findings (2 bugs, 1 convention) in a.rs, b.rs` or
  `no new findings`; a failed review still says it failed, and an overtaken pass ends quietly.
- **sorcerer.nvim v0.14.1** shows the end-of-line text for every scry finding type, not only some.

## 0.14.0 — 2026-12-02

Generators that refuse what they cannot write, and the model says where a method acts.

- **`[[refuse]]` in a `generator.toml`** names the shapes the generator does not write: `for`
  (loops, as a template's `for`), `when` (a condition) and `say` (a sentence template). They are
  decided over the resolved values before anything is planned; any that holds stops the plan with
  the pack's sentence (`spellbook: Persistence does not write this, so nothing was written: …`).
  Checked at load like a template. `spellbook sync` leaves an owned file a refusal meets
  (`owned-broken`, same sentence). The engine names no shape, language or tool.
- **Values in a variant.** The model walk follows a variant's owned fields, so
  `Load::Added { weight: Weight }` is read and laid out. Each inlined value has an `address`, and
  each column an `under_variant`.
- **A waiting step's stale tables.** A storage step that waits on a step whose check fails (the old
  code no longer builds after the root changed) still says the model changed since its tables were
  approved, and Enter opens its form.
- **Where a method acts.** The model gives each parameter a role `position` (a parameter of the
  language's position type, `[shape] position` in its `language.toml`, `usize` for Rust) and a
  `part` (the part whose id it is), and each method `acts_on`, `counts` and `one_path`, and each
  type `id_path`. The pack's templates decide where a form goes. A `usize` parameter used to read
  as role `unknown`.
- **Books:** *The keys*, *Shapes a generator refuses*, *Where a method acts*, the `[shape] position`
  key in *Adding a language*, and the internals chapter on the model walk.

## 0.13.0 — 2026-12-02

Generators that write whole files, and a status for every root.

- **`spellbook status [ROOT] [--json]`** and the LSP command `spellbook.status` give a root's steps
  in every sequence, the holes holding each back, and every root's progress (worked on, not worked
  on, done). A sequence step may give `id` instead of `generator` for a step done by hand (only its
  `done.exists` files and its `check` count), and a sequence may name `start`, the generator that
  makes a new root. A step whose tables were approved before the model changed says so. Asking
  writes nothing. `spellbook.generators` no longer lists sequences.
- **Owned files.** An edit written `[[edits]] create = …, template = …, owned = true` writes the
  file whole, under a first line saying who owns it, and `.sorcerer/spellbook/owned.toml` records
  it. `spellbook sync` keeps owned files current (a formatter's reflow is not a difference) and
  overwrites only a path listed there while its owned line is still on top. New findings
  `owned-stale`, `owned-waits` and `owned-broken`, a doctor row, and
  `spellbook sync --own <generator> --set …` to take over a file that already exists. conjure and
  lackey are told not to edit an owned file.
- **`fields = "public"` in `model.toml`** reports every private field of a root and its owned
  types as a model problem (`Entry.note is private: …`). Rust's shape queries capture field
  visibility (`@field.public`).
- **Template helpers.** `{= for f in fields distinct kind =}` keeps the first item for each value;
  `{= tables.tables[t.parent].type =}` picks a list item by its `name` (a name no item has stops
  the plan); `model.toml` kinds may carry an `import` column; `root.used_kinds` and
  `tables.used_kinds` list the kinds a root uses, ordered by import; `tables.has_parts`,
  `tables.has_lists` and each table's `key` are new.
- **Rows data.** Every column, table and inlined value says where its field sits: `within`,
  `variant`, `part`, `optional` (a table also `field`; an inlined value also `nullable`), enough to
  write a full mapping between a root and its rows. A pack may name a presence column
  (`present = "{= field =}_present"`, `kinds.presence`) so an optional value kept inline whose
  fields are all empty reads back as present.
- **sorcerer.nvim 0.13.0:** a status buffer replaces the checklist float, driven by
  `spellbook status`; an apply started from it opens no hole file.

## 0.12.0 — 2026-12-02

Fixes from the 0.11 trial.

- **A rule may skip matches inside annotated items.** A rule's `except_annotated = "<regex>"` drops
  a finding inside an item whose annotation text matches (`#[cfg(test)]` in Rust, a decorator in
  Python); `#[cfg(not(test))]` is not skipped. A regex that does not compile is refused when the
  rules load. A language declares its annotations in `queries/annotations.scm` (`@annotation`,
  `@annotated`), shipped for Rust and Python; a language without the file has none.
- **A check names the files that changed.** `files changed since the check` now says which file,
  and whether your open buffer differs from the file on disk, or the file changed on disk. A
  check record keeps each covered file's own fingerprint as `each`, so an open buffer that
  differs no longer keeps a step at partly done after the check ran. A 0.11 spellbook refuses a
  record with `each`; older records still read.
- **`spellbook trust`** lists each check by sequence file and step, with a template's parts
  written `<name>`; settings that run code come under their own heading. Projects already trusted
  stay trusted.
- **Clearer stops in spellbook's tables.** An unknown field type says which types would work
  (`the kinds' types are bool, time::Date, f64, i64 and String`), and a step that stops on
  several fields the model cannot read names them all, one line each.
- **lackey: a comment after code is its own region.** A line comment ended on the blank line
  after it, so a comment beside code was joined to the block above (`use x; // why` was asked as
  lines 1-7, not line 7). A comment beside code now joins no neighbour.
- **lackey says when it answers.** An unanswered question shows `lackey: a question · I answer
  it when you save`, a claim `lackey: I check this when you save`; the hint goes when the answer
  starts running.
- **conjure's no-change mark sits on the line asked**, not elsewhere.
- **sorcerer.nvim 0.12.0:** the full review (`C-o`) opens over the form and `q` or Esc goes back
  to it with everything typed; after a pick in a row, focus moves to the row's next tick box;
  the form no longer says a typed value is missing while you type it; conjure says why it did
  nothing (`conjure: nothing to do on this line`, `conjure: no change of conjure's on this
  line`).

## 0.11.0 — 2026-12-01

- **`spellbook init --update`** takes a newer revision of the pack `.sorcerer/pack.toml` records
  (the recorded repository's default branch, or `--pack REPO[@REV]`). The merge is per file:
  untouched files take the pack's change, new files are added, files gone from the pack are
  removed; a file you changed that the pack changed too is kept, with the pack's version written
  to `.sorcerer/pack-new/<path>` and listed. `state/` and the aggregates' records are never
  touched, and the new commit is recorded last. A copy under `pack-new/` you have not merged is
  kept and named by later updates (never dropped); line endings alone are not a change; a file
  renamed by case alone is moved, not lost; a link in the project stops the update before anything
  is written; removals come before writes; a setting that now runs code is listed.
- **Sequences and checks.** A pack's `.sorcerer/spellbook/sequences/<id>.toml` takes a root
  through its generators in order. `spellbook steps <id> [--set root=NAME] [--check] [--json]` and
  the editor's `spellbook.steps` / `spellbook.check` show where the root stands, worked out from
  the project every time: its files, the holes open in them or left by the step's generator for
  the root, and the step's check. With no root named, the first root's checklist is shown, with
  the roots to pick from (`roots: [{name, feature}]` in the reply). Asking for a checklist writes
  nothing (`holes.json` is left as it is).
- **A step's check.** A step's `check` (an array, no shell, with a `timeout`) runs in the
  project's root. Its result goes into the record as `[checks.<sequence>.<generator>]` with the
  command and a fingerprint of the files it covered, and counts only for that command while the
  files are unchanged. A check never loses what was written to the record while it ran, keeps
  nothing when a covered file changed meanwhile, and stops what it left running when it ends; the
  editor stops its running checks when it quits and runs one check per root at a time. The editor
  runs a project's checks only while they are the commands `spellbook trust` was given; a pull or
  a pack update that changes one asks again, and `spellbook doctor` says so.
- **A step is done when every pick is made or left out.** A sequence step's `done.picks` names a
  picks input of its generator; each item that is neither made nor left out shows as
  `<item> new` and keeps the step partial.
- **What use cases need from the model.** `model.toml` takes `constructor` (the function that
  makes a new root) and `edit` (the changing method that edits its values). The model datum gains
  `root.constructor` (`name`, `params`, `returns`, `error`, `error_variants`; empty without one),
  `root.edit`, each method's `error_variants` (an error enum in the root's file) and `edit` flag,
  and on every parameter `many`, `optional`, `target`, `target_feature`, `target_shared` and
  `target_part`; fields and `all_references` gain `target_shared` and `target_part` too
  (`target_part`: the reference names a part of this same aggregate). One-line templates get
  `root_shared`, `root_has_constructor` and `root_has_edit` (`true` or `false`). The "what I read"
  screen shows the constructor (or `no constructor new: create is left out`), one method per line
  with `· refuses …` and `· used by update` on the edit method, and whether a reference's root is shared.
- **Tick boxes over the model, one file per pick, remembered choices.** A `picks` input (`of`,
  `from`, `made`, `unless`) offers the items of a list in a root's model, each `new`, `left out`
  or `made`; its value is a comma list and a template body sees the ticked items. `each =
  "<input>"` on a create makes one file per ticked item, with `item` bound. `when_input` makes an
  edit only for some values of a fixed-choice input or some root facts; `asked_when` asks an input
  only for some roots; `remember = true` keeps an input in the root's record
  (`[choices.<input>]`), and the form says `from the record`. Neovim draws a picks input as tick
  boxes. Older binaries refuse a record with `[choices]`.
- **A hole named after its item.** In a template an `each` edit writes, a hole's name may hold
  values (`{= ? refuse_{= item|snake =}: block | … =}`), and any hole's instruction may hold
  values, `if` and `for`; `[holes."refuse_{= item|snake =}"]` names it as written. Holes in
  different `each` files stay separate.
- **A rule may skip the files written for a shared aggregate.** `except_written_for = "shared"`
  leaves alone every file a record with `shared = true` lists; records now say `shared`. A
  broken record skips nothing and is reported as a `record-unreadable` warning. A record is
  trusted only when the model read now agrees the root is shared; otherwise it skips nothing and
  says so (`record-stale`).
- **Stricter reading of the model and the plans.** An owner field in any wrapper
  (`owner: Option<UserId>`) makes a root one person's, with a note on the screen. A reference is
  a part of its aggregate only when it names, bare, a type its file defines. Two `each` items
  writing one path stop the plan. A hole's filled name must be a name, and an instruction may not
  hold `$`, a backtick, `*/` or `-->`. A value given for an input that is not asked stops the
  plan.

## 0.10.0 — 2026-11-30

- **Breaking: only `.sorcerer/state/` is fenced now.** Models may read the rest of `.sorcerer/`
  (`config.toml`, `scry.toml`, spellbook's generators, guides and records, your notes); `claude -p`
  gets the deny rules `.sorcerer/state` and `.sorcerer/state/**` instead of one for each other
  entry. A link onto `.sorcerer/state/` or out of the project stays fenced and named, and `.env*`
  and `not_evidence` hold everywhere. The rule for tools that keep a memory: keep it under
  `.sorcerer/state/`. Writing stays closed: nothing but an aggregate's record is written in
  `.sorcerer/` by a model or a generator.
- **Tables from the model.** A pack that stores aggregates writes `[tables]` in `model.toml`, and
  spellbook lays the model out as tables by rule: names, keys, parent links, positions, the owner
  column, inlined values and enums. The rule choices are the pack's too (`judgement`, `owner_on`,
  `child_key`, `ordered_lists`); spellbook has no default for any. `spellbook tables <root>` shows
  the screen; changes are `address=value` pairs (a rename, or a choice at a judgement point).
- **A `tables` input** (`type = "tables"`, `of = "<root input>"`) gives a template the layout
  (`tables.tables`, each with `columns`, `path`, `position`, …) and `<root input>_feature` for paths.
  `kinds[f.kind].sqlite` looks a field's or column's kind up in the kinds table.
- **Breaking for packs that lay out tables:** `[tables] variant` and `[tables] names` are required,
  `tag` must filter its `field` (an enum in its own table gives its type's name), and
  `kinds.owner` is required; a column template that uses `suffix` needs `kinds.suffix`. The layout
  datum gains `position` and `parent_column` follows renames; each column gains `core` and
  `refers_to`; the model datum's `all_references[]` also lists references inside enum variants,
  with `variant` and `address`. The screen says `optional` where an earlier build said `NULL`.
- **The record of an aggregate.** A step with a root input writes
  `.sorcerer/spellbook/records/<feature>.<root>.toml` with the plan: the model's shape, the
  approved tables and changes, and what each step created. It seeds the next proposal while the
  shape is the model's now, and says what changed when it is not. A record that does not read
  stops the plan, and one a step cannot write is refused before anything is written. Commit it.
- **Guides on holes.** `[holes.X] guide = "mapping"` names `guidance/mapping.md` beside the
  generator; the placeholder ends with `(guide: <path>)`, `spellbook holes` shows it, and conjure
  sends it whole with that hole, from the hole's line or, with no hole there, a function's one
  guided hole.
- **The editor.** The spellbook window draws a tables control (rename, choose, `u` to put back the
  rule's name, the record's line, a note on every row); `spellbook.form` describes it. In an
  aggregate's file, `vim.lsp.buf.code_action()` offers `Spellbook: <generator> for <Root>` for
  each generator with a root input; the new `spellbook.open` command is its server side.
- **Breaking for editors that read `spellbook.form`: the reply is in full words.** A list input
  carries `flags` (each with `name`, `word`, `label`, `help`, `applies_when`) in place of `flag`;
  every `choices` entry is `{value, label?}` instead of a string; each item carries `flags` and its
  own `problem`; a part carries `applies_when`. A list input also carries `format`, the syntax line.
  `sorcerer.nvim` is updated; any other client reading the old shape must follow.
- **Breaking: a list item that names a missing table stops with a new sentence.** It is
  ``"people" does not exist yet: make it first with crud.`` and is the first item's problem; plans
  and forms now stop on the same sentence.
- **Word flags on list items.** A generator declares `[inputs.X.flags.unique]` with a `word`,
  `label` and `help`; a row reads `title:text:unique` or `title:text:unique?` (flags in any order,
  `?` still means optional) and a template sees `f.unique` beside `f.optional`. A flag word that is
  also a value of a part's table is refused at load.
- **`applies_when` on parts and flags.** `applies_when = { kind = "ref" }` shows a cell only when
  the row's other part matches, and a part that does not apply is not required. A value filled where
  it does not apply is a problem: ``"title" is text, so it points to nothing: clear "projects".``
- **Plain problems, one per row.** `Choose a kind for "date".`, ``"dat" is not a kind: choose
  text, int, …``, `Choose what "project" points to.`, ``"My Field!" is not a name: use letters,
  digits and _.`` The form and the plan's stop use the same words.
- **The format line is generated.** `spellbook new` and `show --form` print `Write each as
  name:kind[:target][:unique][?], separated by commas.` after a stop on a list input; the pack's
  `help` speaks only to the form. The comma text keeps working unchanged.
- **Choice labels from a table.** A `label` column in a `keys_of` table shows beside each choice
  (`reference: points to a row in another table`). A menu part's `except` leaves keys of its table
  out of the menu and refuses them in an item.
- **The spellbook window fills like a form** (`sorcerer.nvim`). Generators sit across the top, the
  form and preview below. Tab, `j`/`k` and the arrows move field to field, and cell to cell in a
  fields table; typing starts editing; finishing a field moves on, and a menu opens by itself when
  you arrive. `a` adds a field: Name, then Kind, then Points to when it applies. Headers are full
  words (Name, Kind, Points to, Unique, Optional), the focused row's problem shows as `Problem: …`,
  and columns hold still while you type.
- **Spellbook reads your domain model.** With a `.sorcerer/spellbook/model.toml` (`roots`, `id`,
  `owner`, `exclude`, `stored`) spellbook reads a hand-written aggregate from plain code, with no
  annotation: the root, the types it owns, the roots it refers to, its owner and its public methods
  that change it. Rust is covered by the shipped language's queries; a language without them reads
  nothing and says so. A bad `model.toml` key is refused with the nearest valid one.
- **`spellbook model`** lists the aggregates and the matched files that are not one (with why:
  `holds two roots, A and B: keep one aggregate per file`). `spellbook model Workout` (or
  `workouts::Workout`, or a file path) prints what was read; `--json` prints the datum. Exit 1 for
  an unknown or ambiguous name or a file that is not an aggregate, 2 without `model.toml`.
- **A root as a generator input.** An `enum` input with `one_of = "roots"` offers the project's
  aggregates; templates walk the model (`root.types`, `t.fields`), checked at load. A template loop
  now walks a path, not only a bare list input. The window preselects the root under the cursor and
  shows what was read; a generator can stop with a root's own sentence, and `must_exist` works
  over roots.
- **`spellbook.model` and a "what I read" code action** (`:Spellbook model` in Neovim) show the
  read of the aggregate under the cursor in a float, as `spellbook model` prints it.
- **A default comes before an enum's only choice.** `spellbook new aggregate --set root=Exercise`
  with one feature in the project wrote into that feature instead of `exercises`. An `allow_new`
  enum never takes its only choice unasked; with no default it stops with "Feature is missing".

## 0.9.0 — 2026-11-29

- **Breaking for packs: every input needs a `label` or a `prompt`.** A pack with a prompt-less
  input no longer loads; add `label = "…"` (two or three words) and `help = "…"` (one sentence).
- **An apply leaves the project building.** `spellbook.apply` writes changed files the editor does
  not have open straight to disk and lands only the open ones as an edit, like a sync. Neovim then
  saves the buffers it changed that had no unsaved edits before; a buffer that did stays dirty and
  the end line names it. A closed file that changed on disk since the plan refuses the whole apply
  before anything lands.
- **The spellbook window in Neovim.** `:Spellbook new` opens one window with the generators, a form
  (menus, text, a row editor for lists) and a live preview of the plan; Enter applies. Under 110
  columns, or with `spellbook.window = false`, the prompt chain is used.
- **`spellbook.form` and `spellbook show <generator> --form`** describe a generator's form: each
  input's label, help, control, choices, filled default, and the problem the plan would stop with.
- **Templated defaults.** `default = "{= model|plural =}"` fills from earlier inputs; the new
  `project` built-in is the project folder's name in snake form (empty when it is not a name). A
  default may name only built-ins and earlier inputs, checked at load.
- **`title` and `plural` filters:** `weigh_in|title` is `Weigh In`, `category|plural` is `categories`.
- **`allow_new = true` on an enum input** accepts a new name (compared in snake form, so `Workouts`
  is the existing `workouts`). **`[[uses]]` take `unless = { exists = "…" }` and `first = true`**,
  so a crud can make its missing feature in the same apply; a folder counts as existing when the
  plan creates a file in it.
- **List parts take `label`, `help`, `suggest` and `must_exist`.** A reference to a table that does
  not exist stops with ``` `people` does not exist yet: run `spellbook new crud` for it first ```.
- **A missing input stops with "<label> is missing".**

## 0.8.0 — 2026-11-28

- **`{= timestamp =}` only goes up in a project.** Two generations applied in the same second
  (`spellbook new crud …` then `spellbook new add-field …`, pasted together) used to write two
  migrations with one timestamp, which ran in the wrong order. spellbook now keeps the last
  timestamp it issued in `.sorcerer/state/spellbook/timestamp` and gives the next one a second
  later when the clock has not moved past it. `--set timestamp=…` still wins.
- **scry keeps generated code generated through `cargo fmt`, and counts inserted code.** spellbook
  records a second fingerprint for each unit it writes, over the unit's tokens alone, which no
  formatter changes; scry skips a unit when either fingerprint matches. Units a generator inserts
  into an existing file are recorded even when the file holds others of the same name (a second
  crud's `impl From<…> for AppError` blocks), and a generated unit a later generator grows (a
  route added to `routes`) stays generated while nobody has edited it. On a replay of the trial
  app's generations followed by `cargo fmt`, a pass now looks at 6 units instead of 113.
- **"make one first" names only generators that write a file the input could choose**, with the
  inputs you already gave filled in: `make one first: spellbook new port --set feature=progress`.
- **conjure fills a hole outside a function.** A spellbook hole in a template or in a language with
  no functions (`<!-- hole tagline: … -->` in HTML) is a place conjure works on, in the editor and
  on the command line: the hole's own line is the unit.
- **conjure removes the `conjure:` note it fulfils.** A note in the language's comment form in or
  just above the changed function is taken out of the landed text whatever the writer did; a step
  that changes nothing leaves it.
- **`conjure --finding ID` needs no `FILE:LINE`.** It uses the finding's own file and line.

## 0.7.0 — 2026-11-28

- **scry skips code spellbook generated and nobody has edited since.** spellbook now records each
  unit a generation wrote whole, with its fingerprint; scry leaves a unit out of the review while its
  file, name and fingerprint still match, and counts it in the summary (`… 140 as generated`). Any
  edit brings it back. `scry --generated` or `[scry] generated = "review"` reviews them all.
  `scry --json` now ends with a `{"summary":{…}}` line.
- **`conjure FILE:LINE --patch`** prints only a git-format patch on stdout (the goal, parse result
  and cost go to stderr), so `conjure … --patch | git apply` works. The plain output gains its
  `+++` line.
- **An input with nothing to choose from** now names the glob that matched nothing and the
  generator that can make one (`make one first: spellbook new port`), instead of asking for a
  value no choice could satisfy.
- **Editors show an input's default.** The language server sends each input's default; Neovim's
  prompt and VS Code's input box start with it.
- **A closed pipe** (`spellbook show crud | head`) ends every program quietly with exit 0.

## 0.6.0 — 2026-11-28

- **Spellbook: list inputs, lookup tables, and templates that loop and branch.** An input of
  `type = "list"` takes several items in one line, read by its `item` pattern:
  `spellbook new repository --set model=dish --set fields="name:text,price_cents:int,notes:text?"`
  (`item = "{name}:{kind}"`; a trailing `?` marks an item optional). `keys_of = { kind = "kinds" }`
  checks a part against `.sorcerer/spellbook/tables.toml`, lookup tables of text a template reads
  as `{= kinds[f.kind].rust =}`; a typo stops the plan naming the input, the item and the allowed
  keys. A template file now loops and branches: `{= for f in fields =} … {= end =}` (with
  `loop.first`, `loop.last`, `loop.index`), `{= if … =}`/`{= elif … =}`/`{= else =}` with `==`,
  `!=`, `not`, `and`, `or`. A line holding only a control tag vanishes whole, so a loop over three
  fields writes three lines. Mistakes (a missing `end`, a part the pattern lacks, a column a row
  lacks, a hole inside a loop) are load errors naming the template line. Both editors ask a list
  as one line of text.

## 0.5.0 — 2026-11-28

- **Spellbook: what a pack needs to start a project.** `spellbook init --pack <repo>[@rev]` copies a
  pack's `.sorcerer/` into the project (keeping the project's own files, refusing a project that has
  a spellbook) and records `{ name, repo, rev }` in `.sorcerer/pack.toml`. A `create` edit may
  `copy = "files/<path>"` a file unchanged (binary too: fonts, minified scripts). `{= timestamp =}`
  is built in (UTC `YYYYMMDDHHMMSS`, `--set timestamp=…` fixes it). `[notes] after = ["…"]` prints
  what to do next once the plan lands (in `--json` as `plan.notes`). Templates keep another template
  language's `{{ … }}` and `{% … %}` as text, so a generator can write an askama or Jinja page; only
  `{{ name }}` around one of the generator's own names is still refused. A generator already ran in
  an empty project; the new `starter` corpus proves it.

- **Breaking: the editor keys are grouped by product.** In both editors the keys you use most sit
  right under the prefix (`<leader>m` in Neovim, `ctrl+m` in VS Code): `a` do this (lackey), `f`
  fix this, `g` generate… (spellbook), `n` next step (conjure), `u` undo the last change, `w`
  why is this flagged? (scry), `q` stop the running task (lackey). Each product has its own group:
  `s` scry, `c` conjure, `b` spellbook, `l` lackey. The descriptions are plain words with no
  `sorcerer:` before them; which-key shows each group under its product's name, and VS Code's
  Command Palette lists each command under its product (**conjure: Next step**). A Neovim
  `keys = { … }` that names an old key is listed by `:checkhealth sorcerer`. Before → now:

  | does | Neovim before → now (setup name before → now) | VS Code before → now |
  |---|---|---|
  | generate… (spellbook new) | `<leader>mn` → `<leader>mg`, `<leader>mbg` (`new` → `generate`, `spellbook_generate`) | `ctrl+m n` → `ctrl+m g`, `ctrl+m b g` |
  | fix this | `<leader>mf` → `<leader>mf`, now the spellbook fix else the line's preferred quick fix; spellbook's only: `<leader>mbf` (`fix` → `fix`, `spellbook_fix`) | `ctrl+m f` → `ctrl+m f` (same fallback); spellbook's only: `ctrl+m b f` |
  | next step (conjure here) | `<leader>mc` → `<leader>mn`, `<leader>mcn` (`conjure` → `next_step`, `conjure_next`) | `ctrl+m c` → `ctrl+m n`, `ctrl+m c n` |
  | undo the conjured change | `<leader>mu` → `<leader>mcu` (`undo` → `conjure_undo`) | `ctrl+m u` → `ctrl+m c u` |
  | undo the last change, any tool (new) | `<leader>mu` (`undo`) | `ctrl+m u` |
  | try the change again with more effort | `<leader>mt` → `<leader>mct` (`try_harder` → `conjure_try_again`) | `ctrl+m t` → `ctrl+m c t` |
  | why this step (conjure) | `<leader>mw` → `<leader>mcw` (`why` → `conjure_why`) | `ctrl+m w` → `ctrl+m c w` |
  | why is this flagged? (scry, new) | `<leader>mw`, `<leader>msw` (`why`, `scry_why`) | `ctrl+m w`, `ctrl+m s w` |
  | review this file now (scry, new) | `<leader>msr` (`scry_review`) | `ctrl+m s r` |
  | dismiss the finding (scry, new) | `<leader>msx` (`scry_dismiss`) | `ctrl+m s x` |
  | list findings (scry, new) | `<leader>msl` (`scry_list`) | `ctrl+m s l` |
  | show the code it cites (scry, new) | `<leader>msc` (`scry_code`) | `ctrl+m s c` |
  | check | `<leader>mk` (the project) → `<leader>mbk` (this file; `:Spellbook check` is still the project) (`check` → `spellbook_check`) | `ctrl+m k` → `ctrl+m b k` (the project) |
  | sync regions | `<leader>ms` → `<leader>mbs` (`sync` → `spellbook_sync`) | `ctrl+m s` → `ctrl+m b s` |
  | list holes (new) | `<leader>mbh` (`spellbook_holes`, `:Spellbook holes`) | `ctrl+m b h` |
  | do this (lackey) | `<leader>ma` → `<leader>ma`, `<leader>mla` (`do` → `do`, `lackey_do`) | `ctrl+m a` → `ctrl+m a`, `ctrl+m l a` |
  | stop the running task | `<leader>mq` → `<leader>mq`, `<leader>mlq` (`stop` → `stop`, `lackey_stop`) | `ctrl+m q` → `ctrl+m q`, `ctrl+m l q` |
  | show the diff | `<leader>md` → `<leader>mld` (`diff` → `lackey_diff`) | `ctrl+m d` → `ctrl+m l d` |
  | undo the task | `<leader>mz` → `<leader>mlz` (`undo_task` → `lackey_undo`) | `ctrl+m z` → `ctrl+m l z` |
  | journal | `<leader>mj` → `<leader>mlj` (`journal` → `lackey_journal`) | `ctrl+m j` → `ctrl+m l j` |
  | open the answer | `<leader>mo` → `<leader>mlo` (`open_answer` → `lackey_open_answer`) | `ctrl+m o` → `ctrl+m l o` |
  | dismiss (lackey) | `<leader>mx` → `<leader>mlx` (`dismiss` → `lackey_dismiss`) | `ctrl+m x` → `ctrl+m l x` |
  | label what you wrote | `<leader>ml` → `<leader>mll` (`label` → `lackey_label`) | `ctrl+m l` → `ctrl+m l l` |

- **Undo the last change** (`<leader>mu`, `ctrl+m u`) takes back the latest change conjure,
  lackey or spellbook made, whichever it was, and says whose (`undo: conjure's last change
  (a.py:12)`).
- **scry has keys**: why, review this file now (the server's new `scry.review` command reviews
  a file at once), dismiss, list findings and show code.
- **spellbook lists holes** in the editor: `:Spellbook holes` and `<leader>mbh` in Neovim,
  **spellbook: List holes** (`ctrl+m b h`) in VS Code.
- **lackey's mark says what it is**: `✦ lackey changed this line in task "refuse late
  cancellations" · 1 file · $0.71` (was `✦ lackey: refuse late cancellations · …`; a file other
  than the one the task was asked in says `· asked in another file ·`, was `· other file ·`).

## 0.4.0 — 2026-11-27

- **Fourteen more languages.** Sorcerer ships TypeScript, TSX, JavaScript, Go, Java, C#, Bash,
  SQL, HTML, CSS, Markdown, YAML, TOML and JSON beside Python and Rust, each as data under
  `crates/sorcerer-core/library/languages/` with a pinned grammar. The code languages are
  reviewed by scry, conjured in (with their test file and imports where the language has a
  convention), and get spellbook's holes, anchors and fixes and lackey's stub offers; the config
  and markup formats get rules, generators, owned regions (in `<!-- -->` or `/* */` where the
  comment closes) and lackey's comments. The user book's new Languages chapter has the table
  and each language's limits.
- **A language with no units is never reviewed or loaded by scry or conjure.** Editing a README,
  a `package.json` or a stylesheet costs nothing and downloads nothing (`skipped (no units)`).
- **Existing projects:** `.html`, `.css`, `.md`, `.toml`, `.yml` and `.json` files now have a
  language, so `spellbook check` and the doctors load their grammars (a download on first use)
  and lackey cuts comments and hunks in them; Markdown is still cut by paragraph.
- **The release carries 16 grammars on each of 5 platforms** (160 files, about 28 MB a platform;
  SQL's is the largest at about 13 MB). The release job fails on a library over the 20 MB scry
  downloads, and the smoke test checks that a TypeScript grammar is downloaded too.
- **New language keys** for a language of your own: `grammar.dir` (a repository holding two
  grammars), `comment_end` (closed comments), `@preamble`, `@prose`/`@heading` captures,
  `[imports] separator` and `{= dir =}`, `[test] dir_replace`. See Adding a language.
- **`spellbook holes` lists a hole once** when a generated file deleted by hand is generated
  again (it listed each hole twice).

## 0.3.1 — 2026-11-27

- **A newcomer can start from the README.** The README links the user book and each tool's
  chapter, and has quick starts for Lackey and Spellbook; the Lackey chapter opens with
  Getting started (Claude Code login, a Jev key from typesafe.ai, `lackey doctor`, what to
  write for a first offer and why a comment inside a function may get none).
- **`lackey doctor` warns.** No model provider and no `JEV_API_KEY` are `warn` rows (with how
  to fix them), not `ok`; only a `FAIL` makes it exit 2.
- **A terminal task says its change is on the disk**, not "in your editor, unsaved".
- **A question under a heading in a new note is answered once**: the heading is its section,
  not a second region.
- **Task titles drop the comment mark** (`# `) and a number such as `0.0` no longer ends the
  title's sentence.
- **VS Code**: `ctrl+m a` on a line with no offer says why; each release attaches the `.vsix`
  files, for VS Code forks while Open VSX does not list Lackey and Spellbook.

## 0.3.0 — 2026-11-27

- **Lackey is released.** The coding agent whose whole interface is your editor ships like
  the other three: the `lackey` program in the release (installers
  `sorcerer-lackey-installer.sh`/`.ps1`), `cargo install sorcerer-lackey`, and the
  Lackey extension on the VS Code Marketplace and Open VSX (`sorcererdev.lackey`), which
  offers to download its program like Scry's. It runs Claude Code (`claude -p`) on your own
  subscription, so it needs `claude` installed and signed in; `lackey doctor` checks.
  The test program `lackey-fake-claude` is built only with the `fake-claude` feature, so it
  is in neither the release nor `cargo install`.
- **Notes are files lackey works on.** Notes moved from `.sorcerer/state/lackey/notes/`
  to `.sorcerer/notes/`, the one place in `.sorcerer/` that is not fenced: what you write in a
  note is triaged, offered, researched on save and done like in any file. Old notes move on the
  next start. A link in the notes onto a fenced path stays fenced.
- **A link in an ignored folder is denied too.** Lackey and `claude -p` research name every
  symbolic link out of the project or onto a fenced path, ignored folders included (a
  force-added ignored link is checked out like any file). A task's write is refused when it
  would land, through a link, in a file no task writes (such as `.claude/settings.json`).
- **Writers are told what a spellbook region is.** When a file conjure or lackey may edit
  holds a `spellbook:region`, the writer is told its lines come from files, and that creating
  the file adds its line on save.
- **Lackey starts tasks fast in a large project.** The symbolic links it denies by name are
  kept between tasks; a task's start walks again only the folders that changed since the last
  one, and checks every known link afresh, so a link made since the last task is still denied.
  The look for links now follows only the project's own `.gitignore` and `.ignore` files (not a
  global gitignore or `.git/info/exclude`) and skips `.sorcerer/`, which is fenced as a whole.
  A project that is not a git repository now honours its `.gitignore` there too, so a link in a
  folder it leaves out is no longer named. On a file system that does not move a folder's time
  when an entry changes (FAT on Windows), nothing is kept and every task walks the whole project.
- **Adopting `spellbook check` on code with debt.** `spellbook check --baseline` records today's
  findings in `.sorcerer/spellbook/baseline.toml`; they show as `(existing)` and never fail, so only
  new breakage does. `spellbook check --since main` judges a branch on the lines it touched.
  `[spellbook.rules]` in `config.toml` makes a rule `hint`, `warn`, `error` or `off` for the project.
  A baseline entry knows the function around its finding and the finding's whole line, so the same
  call written elsewhere is new, and `--since` never lets a pasted copy of recorded debt pass.
- **A fix's import keeps sorted imports sorted.** When the imports' last block is in order, `end of
  imports` puts the new one where it belongs instead of at the end.
- **Spellbook for VS Code:** the plan's title names the inputs taken without asking (an enum with
  one choice), such as `· app bistro, service booking (the only choices)`.
- **conjure tells you what a step did.** After every step the editor shows one message, such as
  `conjure: changed seat_party__test.py (1 line), seat_party.py (2 lines) · <goal>` or
  `conjure: no change · <goal>`, so a change to a file you are not looking at is not missed.
- **conjure says what a rules retry dropped.** When the writer is asked again to keep a spellbook
  rule and the second answer loses a call or definition the first added (it deleted a
  `std::fs::write` instead of moving it into a port), Jev judges each drop and the step says the
  doubtful ones: `asked again for commands-use-ports · dropped: std::fs::write in close_table.rs
  (looks unintended)`. Nothing is held back; scry's next review of the file is told.

## 0.2.0 — 2026-11-24

Spellbook joins scry and conjure.

- **spellbook**, your project's conventions as data: generators (templates with holes an AI or
  you fill, answered input by input, previewed as a plan before anything is written) and rules
  (tree-sitter queries, errors unless they say otherwise; `spellbook check`, with
  `# spellbook:allow rule — why` to let one place break one). Works without a model; conjure
  fills holes when asked. Installers `sorcerer-spellbook-installer.sh`/`.ps1`, or
  `cargo install sorcerer-spellbook`.
- **Spellbook in the editors.** `spellbook lsp`; in Neovim (`sorcerer.nvim`) and in the new
  Spellbook VS Code extension: New (`ctrl+m n`), Check into Problems (`ctrl+m k`), holes as
  snippet placeholders you Tab through, hole and rule marks.
- **Generator inputs with fixed choices** (`choices = [...]` on an enum input).
- **Conjure in VS Code** under `ctrl+m` (`c`, `u`, `t`, `w`) with a conjured mark; a line the
  parser lost is conjured as a broken region to repair.
- **scry**: `list` shows ids, `cost` hides an empty waiting line, `why` uses local time.
- **Windows**: a grammar compiles when the user's folder has letters outside Windows-1252.
- The README is a worked first run.

## 0.1.0 — 2026-11-23

The first release: scry and conjure.

- **scry**, a reviewer in the margin: reviews what you changed and keeps each finding that
  survives a claim check and a nitpick screen. Python and Rust.
- **conjure**, one small change where you ask: `conjure FILE:LINE` prints one; in an editor,
  *Conjure here* (or *Conjure for this finding*) lands it in your buffers and marks it, with
  Undo and Try harder. About $0.001 a change.
- **Three operating systems.** Windows, macOS and Linux, tested in CI on each; one platform
  adapter holds every difference (paths, user directories, the C compiler, starting and stopping
  a runner and everything it started).
- **The editor clients.** `scry lsp` and `conjure lsp` are language servers. Neovim
  (`sorcerer.nvim`, conjure opt-in) starts them; the Scry and Conjure VS Code extensions find
  the program or offer to download their own version, checked against its sha256, and are
  published to the Marketplace and Open VSX with this release.
- **Installers.** Shell and PowerShell installers for each program
  (`sorcerer-scry-installer`, `sorcerer-conjure-installer`), and `cargo install sorcerer-scry
  sorcerer-conjure`.
- **Prebuilt grammars.** The Python and Rust grammars are downloaded prebuilt from the release
  on first use, so no C compiler is needed; any failure falls back to compiling, and a project's
  own grammar is always compiled locally. `scry doctor` says which it did.
- **Spending caps.** $0.25 a pass and $3 a day by default.
- **The eval's two gates.** The recorded reviews of the labelled cases in Python and Rust must
  pass their scores with the project's rules, and a second table holds the bare (no rules)
  scores.
