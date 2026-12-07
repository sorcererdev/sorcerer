# The language-server host

`crates/sorcerer-lsp` is everything about being a language server that is not about one
product. Scry's server (`scry lsp`) is the first product on it (it tracks text only to republish
a buffer that matches the disk again); conjure's server is next, and
uses what the host added for it (the open documents' text, `apply_edit`); spellbook's server (`spellbook lsp`) plugs
in the same way (execute commands, code actions, `publish`, `show_document`,
`apply_edit`), and added one thing: a request answered later, through a `Reply`, so `spellbook.apply`
can wait for the editor to land a fix. A save is a notification with nothing to answer, yet
spellbook's `Product::saved` may still send `workspace/applyEdit` (its owned regions synced on save):
`Client::apply_edit` takes a callback and nothing waits, `Client::is_open` tells it whether a
region file is the editor's to change or the disk's, and `Client::text_of` (spellbook tracks text
for this) gives the buffer's text and the version the edit is tied to (`crates/spellbook/src/adapters/lsp/sync_on_save.rs`).
lackey's server (`lackey lsp`) tracks text, lands each of a task's writes through the
host's landing code, and was the reason that code moved here from conjure and `notify_sorcerer`
was added. No scry type appears in the crate.

It is synchronous like the rest of the workspace: `lsp-server` gives a connection as two
channels, and `lsp-types` the message types (its `Uri`, which `uri.rs` turns into paths
through the `url` crate). There is no async runtime.

## The files

| file | holds |
|---|---|
| `src/serve.rs` | `Product`, the trait a product implements; `serve`, the handshake and the main loop; `unknown_method` |
| `src/client.rs` | `Client`, what a product says to the editor; `WorkDone`, a progress line; `Answer`, the reply to a question; `Applied`, the reply to an edit |
| `src/jobs.rs` | `Jobs`, work to run after a delay, one waiting job per key |
| `src/reply.rs` | `Reply`, the answer to one request, which a product may send after the call that got it returned |
| `src/uri.rs` | `path_of` and `uri_of`: only `file:` URIs are files |
| `src/line_edits.rs` | `LineEdit` and `line_edits` (a new text as the fewest whole-line edits, over the `similar` crate), `same_text`, `in_base_line_endings`, `keep_unterminated_last_line`, `first_changed_line`, `line_after_edit` (where a line of the base is in the new text, moved by the lines added or removed above it), `lines_changed` |
| `src/landing.rs` | landing a change: `Snapshot` and `OpenDocument` (the open documents when it was asked for), `FileChange`, `NewFiles`, `workspace_edit`, `moved_on`, `versioned_text_now`, `Undoing` and `undo_edit` |
| `src/undo_plan.rs` | taking one landed file back: `TakenBack`, `FileDeletion`, `Undo`, `FileUndo`, `undo_of` |
| `src/tool_edits.rs` | the lines Sorcerer's servers land, noted for a server that watches the person's typing: `note_tool_edit`, `lines_tools_landed`, `NOTE_FILE` (`tool-edits.jsonl` in the state directory), `NOTED_FOR` (ten minutes) |

## What the host owns

- **The handshake** (`serve::handshake`). It reads the editor's abilities (`serve::abilities_of`:
  `window.workDoneProgress`, `textDocument.publishDiagnostics.relatedInformation`,
  `workspace.applyEdit`, `workspace.workspaceEdit.documentChanges` and whether
  `workspace.workspaceEdit.resourceOperations` holds `create` and `delete`; an editor that
  announces any resource operation is taken to accept `documentChanges`, since resource
  operations exist only there and Neovim 0.12 announces them and not `documentChanges`) and the workspace
  root (the first workspace folder, else `rootUri`), and announces the product's capabilities
  with the text sync replaced by its own (`serve::open_close_and_save`): open and close, save
  without the text, and no `change`, so nothing reaches a product while the person types. A
  product whose `Product::tracks_text` says yes gets `change: Full` instead.
- **The open documents' text, for a product that tracks it.** `didOpen` keeps the document's
  version and text in the client's state, each `didChange` replaces them with the new version
  and the whole text (the last content change, under full sync), and `didClose` drops them.
  `Client::text_of(path)` reads them; it is `None` for a file not open, and always for a product
  that does not track text. The host keeps the text before `Product::changed` runs, so the
  product sees it already. A change notification never reaches a product that does not track
  text.
- **The open set.** `didOpen` and `didClose` update it before the product hears of them, so
  `Client::is_open` and `Client::open_paths` already agree when `Product::opened` runs.
  Notifications about documents that are not files (`untitled:`, `fugitive://`) are dropped.
- **Requests.** Each goes to `Product::request_later(method, params, reply)`, whose default
  answers at once with `Product::request` by method name; a product answers a method it
  does not serve with `unknown_method` (`-32601`). A product that must wait for the editor
  before it can answer (spellbook's apply, which waits for `workspace/applyEdit`'s reply)
  overrides `request_later`, keeps the `Reply` (it is `Send`) and calls `Reply::send` from the
  callback; the main loop goes on meanwhile. A `Reply` is sent once; one dropped unanswered
  answers with an error (`-32603`), so the editor never waits forever. `shutdown` calls `Product::shutdown` and is
  answered with null; `exit` ends `serve`. So does the editor hanging up (stdin EOF): `serve` then calls
  `Product::shutdown` itself, so a running pass stops. Either way `Client::forget_waiting` drops
  every callback still waiting for a reply, because a callback that holds a `Client` keeps the
  connection's sender alive and so the process with it.
- **Replies.** The server's own requests (`window/showMessageRequest`,
  `window/workDoneProgress/create`, `window/showDocument`) are numbered by the `Client`, which
  keeps what to do with each reply; the main loop hands every reply over by id
  (`Client::replied`). A reply never received leaves its handler waiting, and nothing blocks
  on it. `workspace/applyEdit` goes the same way.

- **Landing an edit**, for a product that writes (conjure, lackey). `landing::workspace_edit`
  turns a change's files (`FileChange`: the path relative to the root, new or not, the text
  before and after, the `LineEdit`s) into one `WorkspaceEdit`: each open file a
  `TextDocumentEdit` at the version in the `Snapshot` taken when the change was asked for, a file
  not open with no version, a new file a `CreateFile` (`ignoreIfExists`) and its text written
  over lines 0 up to 1 (not inserted at 0:0: a new Neovim buffer already holds one empty line,
  which an insertion would leave as an extra last line; an edit past the end is one Neovim and
  VS Code both fit to the buffer, and Neovim then drops the empty last line), or left
  out under `NewFiles::LeftOut`. `landing::moved_on` is the check before sending: an open file at
  another version, a file not open then but open now (or on disk) with other text, a new file
  that is there now. `landing::undo_edit` deletes a created file with `ignoreIfNotExists`: Neovim
  holds a created file only as a buffer until it is saved, and its `delete_file` fails on a file
  not on disk otherwise. `undo_plan::undo_of` plans one file's undo from its text now
  (`versioned_text_now`: the editor's, else the disk's): back to its text before when it is still
  the after-text, nothing when it is already back, refused (`FileUndo::Edited`) when the person
  edited it; `landing::undo_edit` sends the undoings as one edit. Texts are compared with
  `line_edits::same_text`, which ignores line endings and one final newline: an editor may keep
  CRLF lines, and may end every buffer with a newline (Neovim's `eol`) where the change ended
  without one, and neither is the person's edit. The products keep what is
  theirs: which files a change touches, its record, its marks.

- **Telling tools' edits from the person's.** The editor reports every change alike
  (`didChange` with the whole text). So every product edit goes out through
  `Client::apply_tool_edit(state_dir, …)`, which first appends, per edited file, the trimmed
  lines its text edits put there to `.sorcerer/state/tool-edits.jsonl`
  (`tool_edits::note_tool_edit`; written before the request, so the note is there when the
  change is reported). lackey reads `lines_tools_landed(state_dir, file, now)` (the notes
  of the last ten minutes) at each look and leaves those lines out of triage. The note is
  pruned to its last ten minutes once it holds more than 200 lines; a note that cannot be
  written is skipped and the edit still goes.

## The client's senders

`Client` is `Clone + Send + Sync`; every clone speaks over the same connection, from any
thread.

- `publish(path, diagnostics)`: `textDocument/publishDiagnostics`; an empty list clears.
- `work_done(title, message) -> WorkDone`, then `report(message)` and `end(message)`. It sends
  `window/workDoneProgress/create` and holds the begin (and anything after it) until the
  editor answers, as the protocol asks; a refused create drops them. When the editor did not
  announce `window.workDoneProgress`, every call does nothing.
- `show_working(text, places)` and `clear_working()`: the custom notification
  `sorcerer/working`, `{ "units": [{ "uri", "line", "text" }] }` with `line` from 0 (a place is a
  file and the unit's first line from 1), each call replacing the last; the editors draw `text`
  after that line. It is sent only to an editor whose `initializationOptions` hold
  `drawsWorking: true` (`Abilities::draws_working`, read in `serve::abilities_of`); to any other
  both calls do nothing. `clear_working` sends the empty list only when something is shown. The
  clients clear it themselves when the server exits. `show_working_each(places)` is the same
  with a text per place (`WorkingPlace`), for a server doing two things at once (lackey).
- `key_for(action)`: the editor's key for an action by name, from
  `initializationOptions.keys` (`Abilities::keys`), so a mark can name it (`answered in 2026-12-03-why.md ·
  <leader>mlo opens it`); `None` when the editor named none.
- `notify_sorcerer(method, params) -> bool`: a `sorcerer/…` notification of the product's own
  (lackey's `sorcerer/ghost`, `sorcerer/note`, `sorcerer/showDiff`, `sorcerer/save { uris }`,
  which asks the editor to save those files (lackey's *Keep this task*; lackey never saves
  itself), and `sorcerer/task`, a
  running task's whole state for the editor to draw: lackey's chapter, *The task's view*, has
  its shape), sent only to an editor
  whose `initializationOptions.handles` lists the method (`Abilities::handles`, read in
  `serve::abilities_of`); it answers whether it was sent, so the product falls back to a
  standard message (`say`, `show_document`) for any other editor. `handles(method)` asks the
  same without sending.
- `refresh_code_lenses()`: `workspace/codeLens/refresh`, which asks the editor to ask for its
  code lenses again. Sent only to an editor that announced `workspace.codeLens.refreshSupport`
  (`Abilities::code_lens_refresh`, read in `serve::abilities_of`); to any other it does nothing.
  The reply is ignored. Spellbook calls it after a save, after an apply, and when a check starts
  and when it ends, so the lens over a root shows `checking…` and then the new next step.
- `say(kind, text)`: `window/showMessage`, every time (an answer to what the person just did).
- `say_once(key, kind, text)`: `window/showMessage`, at most once per key for the life of the
  server; answers whether it was sent.
- `log(text)`: `window/logMessage`, the editor's log for the server, never shown unasked.
- `show_document(path, selection)`: `window/showDocument` with `takeFocus`.
- `ask(text, answers, on_answer)`: `window/showMessageRequest`. `on_answer` gets
  `Answer::Picked(title)`, `Answer::Closed` for a null reply, or `Answer::Unsupported` for an
  error reply, on the main loop when the reply arrives.
- `apply_edit(label, edit, on_reply)`: `workspace/applyEdit` with the label and the
  `WorkspaceEdit`. `on_reply` gets `Applied { applied, failure_reason }` on the main loop when
  the reply arrives; an error reply is `applied: false` with the error's message as the reason.
- `apply_tool_edit(state_dir, label, edit, on_reply)`: the same, with the edit's lines noted
  first in the project's state directory (none when the project did not open). Products use
  this one; spellbook's `send_edit`, conjure's `land` and undo, lackey's `write_for_task`,
  undo and a placed answer (`placed.rs::land_text`) each pass their project's `state_dir`.

What the editor can do, read at the handshake: `related_information()`; `can_apply_edits()`
(it announced both `workspace.applyEdit` and `workspaceEdit.documentChanges`, without which a
product cannot land an edit tied to a document's version); `can_create_files()` and
`can_delete_files()` (its `resourceOperations` hold `create`, `delete`).

## Threads

The main loop runs on the thread that called `serve`. It never waits on a product's work:
each `Product` method must return at once. Slow work runs elsewhere:

- `Jobs::submit(key, delay, job)` runs `job` on a thread of its own after `delay`, unless a
  later submit under the same key or `Jobs::cancel(key)` comes first. A resubmit replaces the
  waiting job and starts the delay again, which is how a burst of saves becomes one pass.
  Each submit takes a ticket; the job runs only if its ticket is still the live one for its key
  when the delay ends. Dropping `Jobs` drops what is waiting.
- A product may start its own threads (scry's pass worker); they speak through clones of the
  `Client`.

## Plugging a product in

```rust
struct Mine { client: Client }

impl Product for Mine {
    fn capabilities() -> ServerCapabilities { ServerCapabilities::default() }
    fn opened(&mut self, path: &Path) { /* publish what you know about it */ }
    fn closed(&mut self, path: &Path) { self.client.publish(path, Vec::new()) }
    fn saved(&mut self, path: &Path) { /* submit a job */ }
    fn request(&mut self, method: &str, _: Value) -> Result<Value, ResponseError> {
        Err(unknown_method(method))
    }
    fn shutdown(&mut self) {}
}

serve(Connection::stdio().0, |client, _root| Mine { client })
```

Three methods have defaults a product may leave alone: `tracks_text()` (false; read once at the
handshake, like `capabilities`), `changed(path, version, text)` (nothing; called after each
change of an open document, only when `tracks_text` is true) and `request_later(method, params,
reply)` (answers at once with `request`). A product that lands edits asks
`can_apply_edits`, `can_create_files` and `can_delete_files` before it offers to.

Conjure (`crates/conjure/src/adapters/lsp/`, [Conjure](conjure.md#the-server)) is the product that
tracks text and edits: it reads `text_of` for every open document when a change is asked for,
sends one `apply_edit` per change (and per undo) with each open file's version, checks
`text_of` (and the disk) again before it sends, and after the editor answers `applied` checks that
each file reads as sent. Scry tracks no text and never edits. Two things the editors do
that a product must allow for: Neovim answers `workspace/applyEdit` before it sends the
`didChange` for it (its changes are debounced), and checks the version of only the first
document in an edit.

The tests (`tests/serve.rs`, `tests/jobs.rs`) drive the host over `Connection::memory()` with
a product that records what reaches it.

## Editor keys

The editors' keys are the editors' own: no server knows them, except that lackey is told the
open-answer key so a mark can name it (`key_for` above). Both editors lay them out the same way,
under `<leader>m` in Neovim and after `ctrl+m` in VS Code: the common keys right under the
prefix, then one group a product (`s` scry, `c` conjure, `b` spellbook, `l` lackey). A key that
names an action runs the code action of that title on the cursor's line, so the server decides
what a line offers.

- **sorcerer.nvim**: `lua/sorcerer/keys.lua`, `M.table_of_keys` (the name, the key after the
  prefix, the tool that must be on, and the action's title, a command or a named `run`);
  `M.defaults()` is the `keys` table of setup, `M.setup` binds the keys of the tools that are on
  and names the groups for which-key (`name_groups`), and `M.unknown()` is what `:checkhealth
  sorcerer` lists as no key's name.
- **VS Code**: one extension, `editors/vscode/sorcerer/` (`sorcererdev.sorcerer-tools`, Sorcerer Tools), runs all four
  tools. Its `package.json` `contributes.keybindings` has one entry a chord (so a command can have
  two: `ctrl+m n` and `ctrl+m c n`) and `contributes.commands` has category = the product, pinned
  by a unit test to `KEYS` in each tool's `src/<tool>/keys.ts` (`test/unit/<tool>/keys.test.ts`).
  scry's two keys that are no code action are `src/scry/reviewKeys.ts`: review this file now
  sends `scry.review` to the folder's client, list findings opens Problems.
  `sorcerer.keys` (`ctrl+m h`, `ctrl+m shift+/`) is the key list: `src/keyList.ts`
  `keyListItems(manifest, platform)` (pure) groups every `contributes.keybindings` entry by its
  command's tool (`toolOfCommand` in `src/shared/tools.ts`, so the status view's
  `sorcerer.status.*` keys are spellbook's; general, scry, conjure, spellbook, lackey; a key acting
  in the `spellbook-tests` document is spellbook's) in manifest order, labelled with its `mac`
  chord on macOS where it has one, with the command's title and, from a `when` that limits it
  (`focusedView == …`, the results document), where it works (`!terminalFocus`, on the chords that
  work outside an editor, says nothing: it only keeps `ctrl+m` for the terminal's shell, which
  `terminal.integrated.allowChords` would otherwise take as a chord's first key);
  `src/keyListCommand.ts` shows it in a quick pick, and later keys appear with no code.
  `sorcerer.checkSetup` is `src/setupCheckCommand.ts`: for each tool `setupHeaderText` says the
  binary or why none runs, and `doctorRuns` (`src/shared/setupCheck.ts`, pure) names the
  `<tool> doctor` to run with `execFile` in the folder, into the `Sorcerer` output channel; both
  read the plan and the binaries `activate` made.

**The webview.** The spellbook generator window is the extension's one webview (`sorcerer.generate`,
`src/spellbook/generatePanel.ts`; see *The window in VS Code* in the spellbook chapter). Its page
loads only `media/generate.js` and `media/generate.css` (`localResourceRoots` is `media/`), under a
content security policy of `default-src 'none'` with the script allowed by a fresh nonce on each
draw, and holds no state: the extension posts it the form as HTML, escaped in
`src/spellbook/generatePage.ts`, and takes back only the event shapes `pageEventOf` accepts.

**The view container.** `package.json` `contributes.viewsContainers.activitybar` has one container,
`sorcerer` (icon `media/sorcerer.svg`), and `contributes.views.sorcerer` has two views: the spellbook
status, `sorcerer.spellbookStatus` (`src/spellbook/statusView.ts`, see *The status in VS Code* in the
spellbook chapter; its `when` is the context key `sorcerer.spellbook.started`, which
`startSpellbook` sets once it has registered the view's provider, so a window without spellbook
shows no view saying "no data provider") and lackey's task, `lackey.task` (the id it had in the Explorer, so `lackey.task.focus` and
the status bar's click still work; shown the same way once `startLackey` sets
`sorcerer.lackey.started`). The status view's keys are `contributes.keybindings` entries
whose `when` is `focusedView == 'sorcerer.spellbookStatus' && !inputFocus`, so they act only
there and not while typing in the tree's find box. `Enter` has
no binding: the tree's own (`list.select`) selects the focused row and runs its `TreeItem.command`,
`sorcerer.status.enter` with that row. A key binding gets no row, so `r` acts on
`TreeView.selection`, which the arrow keys do not move (the focused row, `activeItem`, is still a
proposed API). The `sorcerer.status.canStart`
context key, set on each draw, shows the `n` button only when the status offers a start. `test/unit/package.test.ts`
pins the container, the views, the keys and their `when`.

**The extension's layout.** `src/extension.ts` `activate` is the whole start, in five steps:
`turnOnToolsOfOldExtensionsOnce` (the first activation, guarded by the globalState key
`sorcerer.migrated`, writes `sorcerer.<tool>.enabled: "on"` to the user's settings for each tool
whose old extension, `sorcererdev.<tool>`, is installed); then the old extensions still running,
`oldExtensionsRunning` in `src/shared/tools.ts` (pure; it is given `vscode.extensions.getExtension`
as the lookup): for each tool, the `OldExtension` that still runs it. An old extension runs when
its `packageJSON` has a `main`; a retired stub has none (`oldExtensionRunning`). Sorcerer 0.17.0,
`OLD_SORCERER` (`sorcererdev.sorcerer`, whose 0.17.1 is a stub), runs all four and wins over a
tool's own (`ownOldExtension(tool)`, `sorcererdev.<tool>`). `sayOldExtensionsRunning` shows
`oldExtensionRunningText(old, tools)` once for each of them (`oldExtensionsToTell` groups the tools
by extension) with an **Uninstall** button for its id. While Sorcerer 0.17.0 runs
(`oldSorcererRunning`) `activate` stops there and registers nothing at all: 0.17.0 registers every
id this extension has, `sorcerer.undoLast`, `sorcerer.keys`, `sorcerer.checkSetup` and the
`sorcerer.status.` ones included, and a second registration throws. Otherwise the plan,
`toolsToStart`, which is pure and gives each tool one `Start`: `blockedByOldExtension` when its own
old extension still runs, else `skip` for `off`, `run` when the binary was found, `offerDownload`
for `on` without one and `skip` for `whenInstalled` without one; then each step in order
(`startedStep`): a blocked tool registers none of its commands (VS Code throws on an id registered twice, which would fail the
whole activation), and a started one goes through `startedOnItsOwn`, so a start that throws is
said and the tools after it still start; last, `registerNotStarted` registers each id of
`notStartedCommands(plan, contributed)` (`tools.ts`: the ids of every `skip` tool, by
`commandsOf`'s prefixes, spellbook's including `sorcerer.status.`, `sorcerer.generate.` and
`sorcerer.tests.`; of a blocked tool only its ids under `sorcerer.`, since its old extension
registers the rest, its manifest's and, through its language client, its server's, all under the
tool's name (`package.test.ts` pins that no v0.16.2 id is under `sorcerer.`); never the `ctrl+m u`
ids, registered whatever starts) with a handler that shows `notStartedText(tool, enabled)`, or
`blockedText(tool)` for a blocked tool, so a key
of a tool that is off or not installed says so where VS Code would say `command 'spellbook.new'
not found`. Each tool's code is `src/<tool>/`, and its entry point is
`start<Tool>(context, shared, binary)` in `src/<tool>/start.ts` (`startScry(context, binary)`:
scry shares nothing); `binary` is what `binaryOf` found, or undefined to offer the download.
`src/shared/` holds the code the tools share, once each: `binary.ts` (`candidates`, `find`),
`download.ts`, `offer.ts`, `working.ts`, `inline.ts`, `lastChange.ts`, `undoLast.ts`, and two
that read the settings and decide what starts: `settings.ts` (`settingOf(reader, tool, key)` reads
`sorcerer.<tool>.<key>` at any level, folder over workspace over user, and falls back to the old
name `<tool>.<key>` only when the new one is set nowhere; `newSettingOf` reads only the new name,
for the settings that had no old one: `enabled`, scry's `signs` and `text`, spellbook's `window`).
An old name is read only while `package.json` declares it, which keeps an old `<tool>.path`
machine-scoped and restricted: an undeclared key has no scope, so a workspace could set it.
Delete a declaration and its read together; `package.test.ts`
(`every_setting_read_under_its_old_name_is_declared_and_a_path_is_restricted`) checks every
`settingOf` read against the manifest. `tools.ts` is the plan. `Shared` (`src/shared/shared.ts`) is what the
tools hold in common: the one `LastChange` and `isRunning(tool)`, which says from the plan whether
a tool starts in this window (spellbook asks it whether to offer conjure on a hole). The old
settings are declared again in `package.json` under "Scry (old names)" and the like, with a
`deprecationMessage`, so VS Code still reads them for `settingOf`. The retired extensions are
`editors/vscode/retired/<tool>/`: a `package.json` with no `main`, no `activationEvents`, no
`contributes`, and `extensionDependencies: ["sorcererdev.sorcerer-tools"]`, so updating one installs
Sorcerer Tools and runs nothing (`test/unit/retired.test.ts`). `retired/sorcerer/` is the fifth,
for Sorcerer 0.17.0 (`sorcererdev.sorcerer`), the one extension's name before the Marketplace
refused it (another publisher holds `sorcerer` there); it is published on Open VSX alone
([Releasing](releasing.md)). A dependency and not an `extensionPack`:
VS Code uninstalls every member of a pack with the pack, so a person tidying up the stub, or the
warning's **Uninstall** pressed while the stub's update waits for a reload, would remove Sorcerer
Tools too; it never uninstalls an extension's dependencies. A dependency the registry lacks fails the
stub's install, so the old extension stays.

**Tests.** `t` (the tests for the code under the cursor), `T` (the file's tests), `j` (go to the
tests and back) and `r` (show or hide the results) sit right under the prefix, and again in
spellbook's group (`bt`, `bT`, `bj`, `br`). `t` and `T` run the server's `spellbook: Test here`
and `spellbook: Test this file` actions; `j` asks `spellbook.testsFor` itself with `editorPicks`
so it can show a list when there are several places and open a file not there yet; `r` draws
`spellbook.testResults`. The results are drawn by spellbook's server
(`sorcerer/testRun`, see [Spellbook](spellbook.md#tests)); the editors only lay the lines out and
colour each role: sorcerer.nvim's `lua/sorcerer/spellbook_tests.lua` (the `spellbook://tests`
buffer), VS Code's `src/spellbook/testCommands.ts` (a read-only `spellbook-tests:results` document).
VS Code draws the server's keys line (`⏎ go to   r run again …`) as it is and binds those letters
in `package.json` with `when: resourceScheme == 'spellbook-tests' && editorTextFocus`: `r`
`spellbook.testAgain`, `f` `spellbook.testFailed`, `x` `spellbook.stopTests`, `q`
`workbench.action.closeActiveEditor`, `enter` `sorcerer.tests.goTo` (`ResultsDocument.goToLine`,
which opens `linkOnLine` of `testView.ts`), `r`, `f`, `x` and `enter` also being `editor/title` buttons (`q` has none).
The server's line is fixed, so the extension tells it nothing; an editor that rebinds them keeps
the server's letters in the line.

**Undo the last change** crosses the tools. Neovim: `lua/sorcerer/last_change.lua` wraps
Neovim's `workspace/applyEdit` handler once (`M.setup`) and remembers each edit conjure, lackey
or spellbook lands (`M.record`: the tool, each buffer's first changed row and its `changedtick`
after; back-to-back lackey edits are one task), the latest last; `M.undo` asks the tool to take
the latest back: conjure's `conjure: Undo` and lackey's `lackey: Undo this task` on the mark
(code `change`, code `task`) nearest the change, through `keys.lua`'s `M.actions_on_row` and
`M.run_command`, or Neovim's undo in each buffer spellbook changed while its `changedtick` is
unchanged. The edits a tool lands while it undoes are not remembered. VS Code: one `LastChange`
(`src/shared/undoLast.ts`, over the pure `src/shared/lastChange.ts`) lives in `Shared`, and each
tool's language client feeds it through the `workspace.handleApplyEdit` middleware
(`shared.lastChange.handleApplyEdit(UNDO_BY)`, where `UndoBy` says how that tool undoes: the
action's title on its mark, or VS Code's own undo). It keeps at most one change a tool, oldest
first (`withLanded`: a tool's new change replaces its earlier one and goes last), and sets the
context `sorcerer.lastChange` to the tool of the latest. `ctrl+m u` is one binding,
`sorcerer.undoLast` under `editorTextFocus`; it takes back the latest change and drops it, so the
next press takes back the change of the tool before. `registerUndoLast` registers
`sorcerer.undoLast` and the old ids (`conjure.keys.undoLast`, `spellbook.undoLast`,
`lackey.keys.undoLast`, hidden from the palette) whatever starts, except the id of a tool whose
old extension still runs (`undoLastCommands`): that one is left to the old extension, which
registers it itself. `LastChange.said()` keeps each line a `ctrl+m u` showed, for the e2e test.
