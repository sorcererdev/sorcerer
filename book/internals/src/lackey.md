# Lackey

`crates/lackey`: a coding agent whose whole interface is the editor. Package
`sorcerer-lackey` (on crates.io and in the release, like scry, conjure and spellbook), library
`lackey`, binary `lackey`, and the test program `lackey-fake-claude`. The test program
has `required-features = ["fake-claude"]`, which only the crate's dev-dependency on itself turns
on: `cargo test` and `cargo build --features fake-claude` build it, while `cargo install` builds
`lackey` alone, and so does the release (`[package.metadata.dist.binaries]` lists only it). The design is the
prototype design of 2026-11-26 in the planning notes (written before the rename to lackey).

## The shape

```
 editor ──LSP──▶ lackey lsp (a Product on sorcerer-lsp; adapters/lsp/)
                   │
                   ├─ run_task ── Agent port ──▶ claude -p (stream-json in and out)
                   │                               │ --mcp-config → lackey mcp ─┐
                   │                               │ --settings   → lackey hook ┤ loopback
                   └─ TaskRunner ◀── loopback port (127.0.0.1, token) ◀─────────────┘
```

A task is one `claude -p` child. Its helper processes (the MCP server that serves the medium
tools, and the hooks) are the child's children, not the server's, so they reach the server
through a loopback port: `127.0.0.1`, a port the system picks, one JSON line in and one out per
connection, and a token of the server's own in every request (`new_token`: 16 bytes from the
operating system's random source, through `getrandom`). Loopback TCP is one code path on
three systems; pipes and sockets would be two. Any local process can connect, so `Loopback`
bounds a peer (`LIMITS`): the request line within 5 s and at most 16 MiB, at most 64
connections answered at once; past that a connection is closed unanswered.

## Module map

**Domain** (`src/domain/`), no I/O:

- `config.rs`: `LackeyConfig` (`[lackey]`), `lackey_config`, `PRODUCT`.
- `task.rs`: `TaskState` (`Waiting`: the run ended with a question open, nothing runs or
  spends; `agent_runs` is running or asking, `is_over` neither nor waiting), `OpenQuestion`
  (`id`, `text`, `options`, `default`, `placed`: the `ReplyPlace` the question went to, read
  as `WaitsOnItsMark` from a line written before questions were placed), `TaskFile`, `TaskRecord` (one line of `tasks.jsonl`;
  the last line of an id is the task; `session_spend` and `question` are read as their
  defaults from a line written before them, so the record's version stays 1; `runner` is the
  process id of the lackey that follows the run, set by `run_by` at a start and at a resume,
  also read as none from an older line;
  `after_its_runner_ended`: running is `interrupted`, asking with a session and a question kept
  is `waiting`, waiting stays; `with_files_settled`: every file saved or undone ends a task that
  is over `kept` or `undone`, and leaves one that is not (waiting) in its state with
  `files_settled` (`FilesSettled`, read as none from an older line) set for its later end;
  `ends_in`: a run's end that is over takes that `kept` or `undone`, and
  `LiveTask::changed_file` clears it on every write, so a resumed run that wrote a file ends
  `done`),
  `TaskRows`, `latest_of_each`, `task_id`.
- `continuing.rs`: the two questions about tasks that triage asks beside a region's kind.
  `task_to_continue` (the latest task asked in the file, when it ended `done` or `kept` with
  a session; when the latest ended any other way, none, and no older task is reached back for:
  ruling R4), `continues_question` (the instruction, the earlier one, its last words and files),
  `MayContinue { task, title, jev }` on `Triaged::continues` and its `offer`, a `TaskOffer`
  (`New`, `Continues` at `CONTINUES_CUT` 0.5 or more, `NewSinceContinuingNeedsJev` when Jev
  gave no word: nothing decides in its place); `WaitingQuestion`, `answers_question` (the
  question, the text, `apart_text`) and `AnswersQuestion { question, title, jev }` on
  `Triaged::answers`, the answer at `ANSWERS_CUT` 0.5 or more.
- `session_spend.rs`: `CostReported::WholeSession` (what `total_cost_usd` covers: the session
  so far), `SessionSpend { reported_total, counted_since }` (on the record) and its `reported`
  and `estimated`, each giving a `RunCost { cost, spend }`: a run's cost is what the session's
  total grew by, less what was counted since for runs with no report, never below 0. A total
  below the last one reported is a count begun again and is counted whole (the difference
  would count nothing and let the task past its cap).
- `plan.rs`: `Step`, `StepState` (`Waiting`, `Doing`, `Done`), `PlanProgress::of` (done of
  total, and the step being done) and `steps_of_todo_write`, which reads a `TodoWrite` call's
  `todos` (`content`, `status` of `pending`, `in_progress`, `completed`).
- `agent_event.rs`: `AgentEvent` (`Started`, `ToolUse { name, input, parent }`, `Plan { steps }`
  (the agent's own `TodoWrite`; a subagent's is a `ToolUse`), `Text`,
  `Thinking`, `Trouble { what }`, `Composing { tool, path, lines }`,
  `Used { message_id, model, usage }`, `Finished`, `SessionGone`) and `events_of_line`, the stream-json reader:
  an `assistant` message's `tool_use` and `text` blocks (`parent_tool_use_id` names a
  subagent's) and its `usage` (the stream repeats a message once per block, under one id), the
  `system`/`init` line's session id, the `result` line's `total_cost_usd` (as
  `CostReported::WholeSession`), `num_turns`, `is_error`, and its text (`what_the_result_says`:
  `result`, else a failed turn's `errors`, else its `subtype`, so a failure's note is never
  empty); `says_the_session_is_gone` reads claude's words (`No conversation found with session
  ID`, a wording from memory, not measured) on its error output or in a failed result
  (`end_of_turn`). A `system` line is read only for `init`, `status` with `status: requesting`
  (`Thinking`: one before each call to the model, measured), `status: compacting` and `api_retry`
  (`Trouble`; these two are not measured: matched by name, so a wrong guess shows nothing), and every other
  subtype (`thinking_tokens`, `hook_started`, `hook_response`, any new one) is nothing.
- `partial_stream.rs`: `PartialStreamReader`, the stateful reader of the `stream_event` lines
  (see *The harness*): `events_of(line, now)` gives a `Composing` for them and defers every
  other line to `events_of_message`. It keeps one `ToolInput` per block `index`: the tool's
  name, what was last told, and an `InputSoFar`, a scanner of the input JSON that reads each
  fragment's bytes once, as it arrives, keeping its place between fragments (the depth, the
  `Place` between tokens, the open string and its `Role`). It reads only the call's own top
  level: the last key, the path's value once its string closes (`file_path` or `path`), and the
  `\n` escapes of the text's value (`content` or `text`); keys in nested values and a key name
  given as a value are passed over. So a long input (a subagent's prompt of megabytes) costs
  the same per fragment as a short one, and a path that comes late is still found
  (`tests/partial_stream.rs` times one, since `domain/` may not read the clock). A block is
  told only once its text has begun (a `Read` or a `Grep` with a `path` is no file being
  written), at most every 500 ms; `now`, the time since the run began, is a parameter so the
  tests move the clock. `told` is set only when an event is passed on, so news the 500 ms held
  back goes out with the next fragment.
- `token_cost.rs`: `TokenUsage`, `usage_of` (a message's `usage`, cache writes split 5m / 1h),
  `Prices` (the known prices, `known: fn(&str) -> Option<[f64; 2]>`, and `dearest`, which a
  model with no known price is counted at; a message that used no tokens, such as claude's
  `<synthetic>` error text, is counted at nothing and leaves the pricing `Known`), `Pricing`
  (`Known` or `UnknownCountedHigh`; `and` adds two), `Spend` (`usd` and its `pricing`) and
  `UsageSeen` (the calls by message id, the last usage of each; `cost` at `Prices`, `[input,
  output]` per million tokens, cache reads at 0.1, writes at 1.25 or 2 times the input price;
  `None` when nothing was seen).
- `status.rs`: `activity_of` (`reading booking.py`, `subagent: …`; a `Bash` call the stream
  shows is `waiting until allowed: make`, since every command passes the permission tool, which
  says `running make` once allowed; Claude Code's `ToolSearch` is `getting ready`),
  `CommandVerdict` and `command_activity` (`waiting for you: ls`, `running ls`, `denied: ls`; a
  chain is named by `programs_of`: the first word of each part split at `;`, `&&`, `||`, `|`,
  `&`, past `NAME=value` and brackets, each once, at most 3, so `ls; cat x` is `ls, cat`),
  and the two `…_text` functions: `status_text` (title, steps or files written, activity with
  its detail, spend, clock) and `home_text` (the same without the title); nothing else formats
  progress. The status line is derived, never written by the agent. `TaskProgress` carries
  the parts (`steps`, the agent's list whose `PlanProgress` is the count, `files_written`,
  `detail`, `spent_usd`, `cap_usd` shown from 75% of it, `elapsed_seconds` (this run), `earlier_seconds`
  (`LiveTask::earlier_seconds`, the record's `seconds_run` when the run started; the clock
  shown is their sum), `Standing`: `Working`,
  `WaitingForAnswer`, `WaitingForPermission`, `Quiet { seconds }`); `home_text` is the end of
  the task's line, `status_text` the status line, and `progress_text` the same without the
  title or the clock, for an editor that ticks its own clock (`sorcerer/task`).
- `task_view.rs`: `TaskView`, the task as an editor draws it, serialised (camelCase) as the
  `sorcerer/task` message and `lackey.taskState`'s answer (the shape is in *The server*):
  `task_view_of(record, progress, home)` builds it, and `with_files`, `with_journal`, `asking`
  and `ended_with` (the done message as an ended task's text) add the rest; `TaskStanding`
  (`working`, `waitingForAnswer`, `waitingForPermission`, `quiet`, `ended`: the record's state
  first, so an `asking` task waits for its answer whatever its line said last), `Place`,
  `FileView`, `QuestionView`, `JournalLine`, `JournalLines` (every entry; `push` gives
  the journal with one more) and `lines_added_and_taken` (over `similar`).
- `mediums.rs`: the seven tools and the permission tool (`tool_definitions`: names, descriptions,
  JSON schemas), `ToolCall` and `tool_call_of`, `Ask`, `AskWay`, `MarkSeverity`, `is_a_medium`.
- `seen_files.rs`: what the agent has seen of each file (bug #16). Three things count, and
  nothing else: a whole `Read` of the main agent's (kept for the run), the agent's own landed
  write, and lackey's own lines over a text the agent had seen whole (`changed_by_lackey`: a
  question placed under the instruction). Writes are kept on the task's record
  (`TaskRecord::written_texts`, `WrittenTexts`), so a resumed run, whose session still holds
  the writes, may write over them again: the demo's resumed task changes the files it wrote,
  unsaved, before its question. Texts are kept as `TextKey`s (SHA-256 of the text with CRLF as
  LF, a leading byte-order mark and one final newline left out: claude's `Read` drops the first
  two, an editor may add the last), so the record stays small. A file is seen while it holds
  any text seen, so a person's change taken back (an answer sent and taken out) brings the
  credit back. `SeenFiles::forget` empties all of it, the record's too, when claude compacts
  the conversation (`AgentEvent::Compacting`, from a `status` of `compacting` or a
  `compact_boundary`; `follow.rs`): the summary does not hold the texts. claude 2.1.332 also
  clears old tool results (`[Old tool result content cleared]`) with no event lackey sees; a
  read whose result was cleared still counts, which is the one gap left.
  `FileRead` is one `Read` as its `PostToolUse` hook reports it (`of_hook_input`: claude's
  `tool_response.file`, `filePath`, `startLine`, `numLines`, `totalLines` and `content`, the
  same object a session file keeps as `toolUseResult`); `covers()` is `ReadCovers::WholeFile`
  or `Part`. A subagent's call gives `None`: claude 2.1.332's hook input schema documents
  `agent_id` as "present only when the hook fires from within a subagent … absent for the main
  thread", with `agent_type` beside it (alone, `agent_type` marks the main thread of an
  `--agent` session, which lackey never starts), so either field present means no credit.
  The oldest claude known to mark a subagent's call is 2.1.309 (`claude_version.rs`,
  `MIN_CLAUDE_FOR_SUBAGENT_READS`; 2.1.309, 2.1.325, 2.1.331 and 2.1.332 were read); an older
  one sends neither field and cannot be told apart, so `lackey doctor` warns below it
  (`claude_version_finding`). `covers()` is also `Part` for a read claude cut at its token cap
  (`truncatedByTokenCap`). A read answered with claude's "unchanged since last read" stub (not
  seen in 1,092 local sessions) has no `file`, so it records nothing, and the file is then
  changed with `edit_file`. The agent's Bash inherits the way back, so `lackey hook
  post-tool-use` with a made-up `Read` could mark a file seen; every command is asked about, so
  that needs the person's yes. `seen(path, now)` is `Seen::Whole`, `WholeBeforeItChanged` or
  `NotWhole`. What lackey hands over does not count:
  claude cuts a long MCP tool result (`MAX_MCP_OUTPUT_TOKENS`, 25,000 tokens by default in
  2.1.332, or a server-side setting), and a hook's `additionalContext` may be shortened too, so
  the agent may not have had the whole text of a refusal or a diff. A file too long to `Read`
  whole is changed with `edit_file`.
- `file_now.rs`: `FileNow::{Absent, Text, Unreadable(why)}`, a file as a medium finds it. Only a
  file that is not there is `Absent`: one that is not UTF-8, or that cannot be read (a folder,
  no permission), is `Unreadable`, so it is never written over as a new file (journaled as
  created, and deleted by undo).
- `exact_edit.rs`: `with_one_replaced(text, old, new)`, `edit_file`'s change: `old` must be in
  the text exactly once (overlapping places count; `places_of` searches on from one character
  past each place found), else an `EditMissed` (`NoSuchFile`, `NothingToFind`, `NotFound`,
  `FoundMoreThanOnce(n)`) whose `text()` the agent reads. `old` is looked for in the text with
  CRLF read as LF (`PlainLines`, which maps a place back to the text's bytes), since the agent
  copies it from `Read`; `new` is written in the file's own line endings
  (`in_the_files_line_endings`: CRLF when most lines end so), and the rest of the file is left
  byte for byte.
- `claude_version.rs`: `ClaudeVersion` (`of_version_output` reads `2.1.332 (Claude Code)`),
  `MIN_CLAUDE_FOR_SUBAGENT_READS`.
- `loopback_message.rs`: `LoopbackRequest { token, task, body }` with `RequestBody::Edits |
  Tool | Permission` (`Edits` carries the `FileRead` of the `Read` the hook follows, when there
  was one), `LoopbackReply`, and the three environment variables of the way back.
- `edits_text.rs`: `FileEdit`, `diff_text` (unified, two lines of context),
  `edits_context_text` (the hook's text) and `unsaved_edits_text` (the first message's).
- `permissions.rs`: `AllowedCommands` (`permissions.json` version 2: exact command lines,
  `allows`, `with`), `CommandPrefixes` (version 1, first words, and `migrated`), `always_for`
  (the line *always* remembers, or `None` for a chain, a glob or a tree reader),
  `words_naming_paths`.
- `tree_readers.rs`: `TreeReaders` (`shipped`, `reads_tree`) over
  `library/tree-readers.toml`, the commands that read whole trees: each a program, a
  subcommand for one that has them, and `always` or the `options` that make it one. It is
  data because sorcerer's code names no tool. A word is matched by `program_name`: its file
  name, unquoted, lower case, less a Windows suffix (`.exe`, `.cmd`, `.bat`, `.com`), so
  `C:\tools\RG.EXE` is `rg`.
- `paths.rs`: `project_relative` (conjure's `lexical_relative`, copied), `is_never_written`
  over `library/never-written.toml` (data, like the tree readers: names any part of a path may
  not be, ignoring case: `.sorcerer`, `.git`, `.claude`, `.mcp.json`, `.envrc`). In the notes the
  leading `.sorcerer` does not count. `writable` (`tool_calls.rs`) checks it on the path as
  written and on where it resolves (`Fences::relative`), since a write follows a link: a note
  that is a link onto `.claude/settings.json` is refused.
- `budget.rs` (`spent_today`, `triage_spent_today`: Jev's errands under `decide` and `place`
  together, `day_allows`, `triage_allows`),
  `estimate.rs` (`estimate_usd`: the median after five tasks), `log_text.rs` (`usd`, `asked_text`
(the person's words without comment marks: a reply note's heading),
  `title_of`: the first sentence, ended only by `.`, `?` or `!` before a space or the end,
  without the comment marks in front (`without_comment_marks`); `OfferPrice`, `offer_subject` (the person's words, `RegionRecord::words_to_quote`, set by `cutting::persons_words_in` as `RegionRecord::persons_words`: the run of lines holding the latest change; `Estimate`; the first word keeps its case when it has an inner capital, `lowered_first_letter`; or `fill in <unit>` for a rule's stub), `offer_title`, `offer_mark_text` (the float: what you wrote, what would run, how Jev read it, the keys), `done_text`,
  `task_mark_text`, `task_line`), `prompt.rs` (`EDITOR_RULES`; `WritesLand` and `agent_rules`,
  which adds `ON_THE_DISK` for a task from the terminal so its closing notify does not call the
  change unsaved; `TaskPlace`, `task_prompt`).
- `region.rs`: `Region` (id from the file and the squashed text, `RegionPlace`: comment,
  prose, stub, hunk), `found_in` (where its lines are now, nearest its old place; `None` once
  they changed), `asked_at` (the line the person changed last, counted from the region's first;
  `#[serde(default)]`, so a record kept before it reads as 0, the first line), `asked_on` (sets
  it), `asked_line` (`found_in`'s start plus `asked_at`: where a working mark goes), `region_id`.
- `cutting.rs`: `Shape`, `ShapeUnit`, `persons_changed_lines` (over `similar`: the changed
  lines less a line a tool landed, a line already in the file, a change that is the same text
  once `layout_free` takes out whitespace, brackets, commas, semicolons and quote marks, a line
  of layout only; a deletion gives no line at all (`Change::persons_lines` reads only the new
  range), so deleting a question and lackey's answer never makes the code after them a region,
  and deleting a line from a comment never re-cuts the rest of it, whose text is all old;
  `tests/deletions.rs` pins this through the real grammars), `regions_of` (comment
  blocks touching a change (`comment_blocks`: a comment whose `CommentPlace` is `OwnLines` joins
  the one on the line before; one that is `BesideCode`, as in `use a; // why?`, joins nothing
  above it, so a question typed after code is that line alone and never takes in a doc comment
  above it; only a comment on the next line that starts at its `column` carries it on); then `prose_and_code` splits each run into its prose lines
  (`Shape::is_prose`: every line of a file no language read, else the lines inside the
  language's `@prose` and `@heading` captures, comment blocks left out) and its code lines; prose
  paragraphs touching a change, less one made only of headings when the run touches another
  (`without_lone_headings`, with `Shape::is_heading`: a `@heading` line, or
  `triage_context::is_heading` in a file no language read), so a new note's `# Questions` over a
  question is not a second region answered twice; over the code lines, stubs, and the rest as hunks
  of at most 40 lines with a letter in them; each region is `asked_on` its `last_changed_line`:
  the first line, inside it, of the last changed run touching it, so a question added under a doc
  comment is asked on its own line and a stub typed whole on its first). `Shape` holds `comments` (each a `CommentLines`: its
  lines, its `CommentPlace` and its `column`), `units`, `prose`, `headings` and `has_language` (a language
  covers the file and its grammar parsed it).
- `triage.rs`: `Kind`, `Triaged`, `KIND_CUT` (0.25: the kinds other than aside together) and
  `ADDRESSED_CUT` (0.12: "do you want it answered, checked or done now"), `free_kind` (a stub
  is an instruction), `questions_for` (the four questions, sharing the region's `text`,
  `where` and its context through `state_of`, so Jev takes them as one request), `verdict_of`
  (the likeliest kind other than aside, from the choice's distribution: `likeliest_ask`).
- `jev_window.rs`: `JevWindow` (`Fitted`, `Exceeded`): whether a request fitted in what Jev can
  read; `of_failure` maps `Error::TooLong` to `Exceeded`. Triage, placement and the final text
  each give it back or act on it, so a request too large for Jev is said, never cut.
- `triage_context.rs`: what Jev reads beside a region. `TriageContext` (`around`, `section`,
  `session_changes`), `context_of`, `around_text` (the whole file, the region's lines
  marked `> `, never cut), `section_text` (for a paragraph: the heading above it, from the marks in
  `library/prose.toml`, and whether the section holds anything else; `section_of` gives it as a
  `Section`, which placement reads to tell an empty section), `session_changes_text`
  (`SessionDiffs` in order, every diff whole, then the whole latest change: nothing is cut or left
  out, and no size constant exists; what does not fit Jev's window fails in `Jev::ask`, see the
  models book), `latest_change` and `added_file_diff` (over `similar`). `triage_change` gives
  back a `Triage { acted_on, jev_window }`; when Jev says `Error::TooLong` it is
  `JevWindow::Exceeded`, and `Server::triage` shows the warning once a session for each file
  with `say_once("jev-too-large:<file>")`, naming the file (`jev_cannot_read_text`): the file
  and the branch's changes are read whole together, so either can be what is too large. The strategy was chosen on the triage corpus
  (below); its report is in the notes (the triage-context report of 2026-11-27).
- `region_record.rs`: `RegionRecord` (the region, its triage, its `Reply` with where an answer
  was `placed`, dismissed), `ReplyVerdict`, `RegionRecords` (`regions.json`, `Versioned`),
  `Label` (a line of `labels.jsonl`; an overrule of a placement carries a `PlacementLabel`);
  `offers_a_task` (an instruction, or a claim that does not hold),
  `waits_for_a_reply`, `verdict_is_out_of_date` (a claim verdict whose `Reply::rests_on` no
  longer matches the disk, or has none).
- `rests_on.rs`: `RestsOn` (a file, optionally the lines, and the `Fingerprint` of that text
  from `sorcerer_core::domain::fingerprint`; `is_unchanged_in` looks for any run of as many lines
  with that fingerprint, so line numbers moving does not count as a change), kept in `Reply::rests_on` when a claim is checked:
  the cited spans, or, when no citation could be pinned down, the whole cited files.
  `Reply::rests_on` is `None` for a verdict an older version kept (`#[serde(default)]`), which
  counts as out of date once, so the claim is checked again and the new verdict carries it.
  `answer_saved` takes a record when `needs_a_reply` (waits, or out of date), so a changed
  citation re-checks the claim and `put` replaces the stored verdict; a call that fails
  (`replaces_a_verdict_with_a_failure`) leaves the earlier verdict. Code the checker did not
  cite is not fingerprinted, so absence (a missing caller) cannot trigger a re-check, and a
  `CannotTell` that cited nothing readable has `Some(vec![])` and is never re-checked.
- `answer_prompt.rs`: `question_prompt`, `read_answer` (`LONG:`, the `path:line` citations).
- `placement.rs`: where a reply goes, asked of Jev. `ReplyToPlace` (what was `asked`, the
  `reply`, its `ReplyKind`: answer, report, question; for a question its `QuestionOptions`;
  `AskedIn`: a comment in code, a docstring, prose, a note, an empty section; the lines
  `around`), `ReplyShape` (lines, sentences, heading, list, table, fenced block, citations,
  counted by code), `placement_question` (one choice, `inline` or `buffer`; a question also
  gets `options` and the `discussion` line of R1; the reply is sent whole, never cut),
  `inline_likelihood`, `placement_of` (inline
  at `INLINE_CUT`, 0.5, or more, when the reply `InlineFit::Fits`), `comment_fit` (a reply
  holding the closing mark of a file whose comments close does not fit), `Placement`
  (`Inline`, `NewBuffer`), `ReplyPlace` (`Inline { written }`, the text as it went in, so it can
  be taken out; `Note { path }`; `WaitsOnItsMark`), `Placed` (with Jev's inline likelihood, for
  the labels), `origin_line_text`, `PLACE_VERB` (`place`).
- `final_text.rs`: a task's last words (R8): `FinalTextKind` (question, report, nothing),
  `final_text_question` (the whole text and everything the turn already told the person,
  uncut: a question at the end of a long report must reach Jev),
  `final_text_kind_of`, and the rule without Jev, `ends_in_a_question`.
- `scry_notes.rs`, `rules.rs`: scry's findings file and steering file, read by lackey's own
  readers (copies of conjure's: products never import each other). `rules_text` gives the rules whole, never cut; they go into the agent's task prompt, not into a Jev question.

**Ports** (`src/ports/`): `agent.rs` (`Agent::start(&TaskRequest) -> Running`;
`Running::next_event(wait)`, `close_input`, `stop`; `TaskRequest`, `WayBack`, `NextEvent`,
`Session::{New, Resumed(SessionId)}`; `SessionId::parse` takes only letters, digits, `-` and
`_` after a letter or digit, so an id read back from `tasks.jsonl` can never be read as a flag
after `--resume`; `Running::error_output`, what the agent wrote on its error output, once it
ended),
`editor.rs` (`Editor`: `notify`, `mark`, `ghost`, `write_file(task, file, text, expected) ->
Written` (`Landed { before, after }` with what landed, `MovedOn`, `Refused`; `expected` is the
`FileNow` the medium decided on, and `not_as_expected` refuses the landing when the file is no
longer so, or is unreadable, which closes the window between the check and the write),
`file_now(file) -> FileNow` (the buffer's text, else the disk's, `file_on_disk` in
`disk_editor.rs`: only "not found" is absent; `FileNow::differs_from` compares as `TextKey`
does), `holds_unsaved(file)` (the editor's buffer is not the disk's text, so a `Read` cannot
show it; none on the disk editor), `reply(&TaskReply)
-> ReplyPlace` (a task's note, its final text or its question, placed by the editor; a
question's `TaskReply::options` reach Jev), `ask(task, &OpenQuestion, wait) -> Asked`
(`Answered`, `NotYet`, `Dismissed`; a wait of zero puts the question up and returns at once),
`ask_permission(task, &PermissionAsk, wait) -> Option<String>` (a command's yes or no),
`edits_since_look`, `progress`, `journal_entry`, `files_not_saved`, `files_not_saved_named`,
`finished`), `reply_places.rs` (`ReplyPlaces`: `write_inline`, `write_note`, the two places one
reply can go), `task_store.rs`, `journal.rs`,
`permission_store.rs`, `project_context.rs` (the unit at a line, scry's notes near it, the
rules), `syntax.rs` (`Syntax::shape`, `comment_marks`), `region_store.rs` (`RegionStore`:
`get`, `of_file`, `put`, `label`), `session_changes.rs` (`SessionChanges::diffs`: the branch's
changed files, the region's first), `clock.rs`.

**Use cases** (`src/usecases/`): `run_task/` (below), `triage_regions.rs` (`triage_change`,
`TriageDeps` with `TasksNow` (every task, and the `WaitingQuestion` the latest open question
is), `Look` with `talk` (an open question's lines and the answer typed under it in this file:
`regions_to_triage` leaves out every region on them, so a typed answer costs no call and is
never an instruction), `acted_on_in`; `asked_of_jev` adds `answers_open_question` as a fifth
question per region while a task waits, read by `verdict_with_answer`; `with_continuing` asks
`continues` of each instruction, in one more batch, when `task_to_continue` finds a task in
the file, and keeps `MayContinue` with no word from Jev when it cannot be asked), `answer_regions.rs` (`answer_saved`, `AnswerDeps`),
`label_region.rs` (`label_region`, `dismiss_region`, `label_placement`), `place_reply.rs`
(`place_reply`: Jev asked within the triage cap (`asked_of_jev`), then `write_as` the placement
with its origin line; no answer is `WaitsOnItsMark`; it gives back a `PlacedReply`, the `Placed`
and its `JevWindow`; `PlaceDeps`, `Origin`), `offer_task.rs` (`offer_price`),
`end_task.rs` (`record_task_end`; `record_files_settled`, applied to the task's latest record,
not the editor's copy from its end), `report_cost.rs` (a day a row, by verb), `show_log.rs`.

**Adapters** (`src/adapters/`): `claude_agent.rs` (`ClaudeAgent`), `loopback.rs` (`Loopback`,
`ask_loopback`), `helper_way.rs` (`HelperWay::from_env`, `ask`), `mcp_server.rs` (`serve_mcp`),
`hooks.rs` (`hook_output`), `task_runner.rs` (`TaskRunner`: the loopback open, the live tasks by
id; `start`, `resume`, `run`, `answer`, each start made findable first by
`findable_while_starting`, which hands the live task to the caller before its agent starts:
the server keeps it for the task's view), `jsonl_task_store.rs`, `markdown_journal.rs`, `json_permissions.rs`, `project_context.rs`
(`FilesContext`), `scry_files.rs`, `steering_files.rs`, `state_files.rs` (`StateFiles`: every
path under `.sorcerer/state/lackey/`), `notes_dir.rs` (`NotesDir`: `.sorcerer/notes/`, the
notes' one writer: `write_task_note`, written only when missing (a note already there is the person's and is never rewritten); `add_to_task_note` and `add_task_reply`, which append a task's reply to its note; `write_reply`, a placed answer's dated note (`2026-12-03-<question>.md`, `-2` on a clash, made with `create_new` so a taken name is never written over); never through a link, and
only in the project's own directory; `move_from` moves notes from the old `notes/` under the
state directory, only when no link stands on its way (`is_inside_as_spelled`), which `LackeyServer::start` and `wiring::notes_dir` call; a new kind of note
is one more method naming its file), `disk_editor.rs` (`DiskEditor`, the command line's
editor; its `writes_land` is `OnTheDisk`, which `start_task` turns into the agent's rules with
`agent_rules`; the `Editor` trait's default is `InTheEditor`), `grammar_syntax.rs` (`GrammarSyntax`: comments, prose and headings from core's `Captures`
(`COMMENT`, `PROSE`, `HEADING`, their lines read by core's `unit::lines_of`, so a line comment
that takes in its newline ends on its own line, not the next; `comment_lines` makes a comment
`BesideCode` when text other than whitespace shares its first line before it or its last line
after it, a leading byte-order mark not counted), units from `units_of`, stubs from `facts_of_units`'s
`body_empty`; a unit's lines are its whole span, so a stub's region takes in the signature and
doc comment the language joins to it, and a change to that signature is part of the stub, not a
hunk of its own (`corpus/languages/haskell/cases/regions/stub-signature`). A stub region becomes
an instruction; the task writes files with `write_file`, so nothing replaces the region's lines
and a wider region only gives the task more of the stub to read; a file whose grammar does not load or parse is `Shape::default()`, prose throughout), `git_session.rs`
(`GitSession`: the merge base with `origin/HEAD`, `main` or `master` through core's
`CodebaseView`, `changed_since` less what the `Fences` refuse, each file's `diff`, a file git
does not track as `added_file_diff`, all of them), `json_region_store.rs`,
`system_clock.rs`, `wiring.rs` (`live_agents`: the agent builder, holding one core
`FencedLinksCache` per project root for the server's life; `task_deps`, `WireAgent`), and `lsp/` (the
server, below).

**Command line** (`src/cli/`): `run_cli.rs` (`main`, `main_with`, `Wiring`), `arguments.rs`,
`run.rs` (`lackey FILE:LINE "…"`, `terminal_runner`), `answer.rs` (`lackey answer TASK "…"`,
`answer_here`), `mcp.rs`, `hook.rs`, `cost.rs`, `log.rs`, `doctor.rs`
(`doctor_rows`, a `DoctorRow` each with a `Finding` (core's `domain/doctor.rs`, shared with conjure): `Ok`, `Warn` or `Fail`; no provider and
no `JEV_API_KEY` are `Warn`, printed `warn`, and only a `Fail` makes the exit code 2),
`trust.rs`, `lsp.rs` (`lackey lsp`), `console.rs`, `format.rs`.

## A task, end to end

`TaskRunner::open(deps)` opens the loopback port with a handler that finds the live task a
request names and calls `run_task::answer_request`. Then `TaskRunner::run(order)`:

1. **Start** (`start.rs`, `start_task`). `refuse_a_spent_day` (`spent_today` over the ledger
   against `budget_per_day`); the record, `running`, appended to `tasks.jsonl`; the
   instruction journaled; the first message (`task_prompt`: the instruction, where it was
   written, the unit around it from `ProjectContext::unit_at`, scry's open findings near it, the
   rules, the editor's unsaved edits, less a fenced file's: `sendable`; and core's
   `generated_regions_line` when the file holds a spellbook region); `Agent::start` with the
   way back, `Session::New`, once the live task is findable by its helpers (`TaskRunner::start_with` inserts it in
   the `before_the_agent` step: an agent may call back before `start` returns). An instruction in a fenced file is refused (`TaskRefused::Fenced`). A start that
   fails is recorded `failed` and said (`TaskRefused::NotStarted`).
2. **Follow** (`follow.rs`, `follow_task`), on the calling thread: every 200 ms it checks the
   task's `Cancel` (a stop) and takes the next event. A session id is recorded; a tool call
   becomes the status line (`activity_of`, then `show_activity` in `showing.rs`, which builds
   the `TaskProgress` and calls `Editor::progress`) and a journal line, and a medium's call
   marks the turn as spoken. A `Plan` event is the step list (`show_steps`: the count moves,
   and each step newly ticked is journaled as `step done`); the agent's own text (not a
   subagent's) is journaled as `said`. Each journal entry the person would want to see live
   goes through `follow::journal`, to the journal file and to `Editor::journal_entry`, which
   the language server keeps for the task's view: the loop's `said`, `step done` and `tool`,
   the permission tool's `tool` lines for a command, and the final text posted. Every event, and every request a helper makes, is news
   (`heard_from_the_agent`); with none for 30 s the loop's wake-up (`show_quiet_when_due`)
   shows `Standing::Quiet`, again every 10 s, unless the task is `asking` or a command waits
   for the person (`Shown::quiet_is_due`; the time of such a wait is not silence, so the count
   starts again when it ends). A command
   the person was asked about is shown by its verdict (`LiveTask::take_command_verdict`):
   claude's stream may show the call after the answer. When it shows the call first, the answer
   that follows is not kept (`Verdicts` in `task_deps.rs` counts the calls shown before their
   answer), so a later run of the same command is never shown by an old verdict. A message's `Used` is kept on the
   `LiveTask`; the status line's amount is `LiveTask::spent_so_far`, a `Spend` (the record's
   cost from the task's earlier runs plus `cost_seen`, with `cost_seen`'s `Pricing`, which
   `progress_of` puts on `TaskProgress::pricing`; `status.rs`'s `spend_part` adds `(price
   unknown, counted high)` for `UnknownCountedHigh`). **The cap stop:** after each event, when
   `spent_so_far` reaches `budget_per_task` the loop stops the agent and ends
   `Ending::CapReached` (`stopped`, `cap_spent_text`). The cap is lackey's own:
   `--max-budget-usd` knows nothing of earlier runs and did not stop a resumed run whose session
   was over it (measured). `SessionGone` ends `Ending::SessionGone`. The output ending with no
   result is `ended_with_no_result`: `Ending::AnswerNotTaken` for a resumed run
   (`LiveTask::answering` holds its question) that not one event came from, else
   `Ending::EndedEarly`, each with `Running::error_output`. `Started` goes through
   `in_session`, which starts `session_spend` from nothing when the id is not the record's.
   `Finished` closes the agent's input;
   its final text goes to `post_final_text` (R8): `sorted_by_jev` asks `final_text_question`
   (with `LiveTask::told_so_far`, the turn's notifies and notes) through `TaskDeps::decider`
   within the triage cap; a report is `Editor::reply`'d (placed); a question goes to
   `park_on_the_question`: placed as a question, kept on the record as an `OpenQuestion` and put
   up with `Editor::ask` at a wait of zero, so `state_after` parks the task `waiting` on it;
   nothing new is journaled; an `Error::TooLong` (`JevWindow::of_failure`) is journaled as
   `FINAL_TEXT_TOO_LARGE`. Without Jev's answer, `sorted_without_jev`: a text ending in `?` is a question,
   one the turn covered with a medium is nothing new, else a `notify` when it is one line of at
   most 200 characters, a report when longer.
3. **Helpers' requests**, meanwhile, each on a loopback thread (`answer_request.rs`):
   - `Edits` → `saw_read` first (`answer_request.rs`): a whole `Read` of the main agent's
     (`FileRead::covers`) records the text it showed on the `LiveTask` (`read_whole`), keyed by
     the path relative to the root; the read's own text is kept, not the editor's, since `Read`
     shows the disk and a buffer may hold unsaved edits. Then `edits_for_agent` (`feed.rs`); the
     diffs it hands over do not count as seen.
   - `Tool` → `answer_tool_call` (`tool_calls.rs`): the arguments read (`tool_call_of`; a
     missing one is an error result naming it), paths checked (`Target::writable`:
     `project_relative`, the fences, never a path `is_never_written` names), then the editor.
     `write_file` reads `Editor::file_now` and asks `why_a_write_may_not_land`: a new file may
     be written; an unreadable one never (`unreadable_text`); an existing one only when
     `LiveTask::has_seen_whole` says the agent saw that text, else it is refused
     (`refusal_over`): `unsaved_in_the_editor_text` when `Editor::holds_unsaved` (a `Read`
     shows the disk, so only `edit_file` is named), else `changed_since_seen_text` when it saw
     an older text, else `not_seen_whole_text`. `refused` gives the agent the file's text now
     after why, once per text in a run (`LiveTask::handed_before`; again, it is told the text
     is the one an earlier refusal showed), and the journal why with the text's size and
     `TextKey::short` (`refused_entry`), never the text. That text does not count as seen.
     Because the rule lives here and not in an editor, the disk editor and the language
     server's editor both obey it. A resumed run's `LiveTask` starts with the record's
     `written_texts` and no reads. `edit_file` reads `Editor::file_now`
     (absent: `EditMissed::NoSuchFile`; unreadable: refused as above, never pointed at
     `write_file`), makes `with_one_replaced` (a miss is refused with `EditMissed::text`), and
     lands the result the same way. Both land through `land` and `Editor::write_file` with a
     `Landing` (`whole` for `write_file`, `part` for `edit_file`) that carries the `FileNow`
     decided on as `expected`: the file's text before is journaled once
     (`Journal::keep_before`), the file counts as the task's, the answer is `written: …`
     (`written_text`: `(in the editor, unsaved)`, or `(saved to the disk)` where
     `Editor::writes_land` says so, with `generated_regions_line` added when the text holds a
     spellbook region), and what landed (`Written::Landed::after`) counts as seen when
     `SeenOnceLanded::All`: after a `write_file`, or after an `edit_file` of a file seen whole
     before it. `Written::MovedOn` answers an error with the file's text now. `ask` → `ask_the_person`
     (R1, R3): one question waits at a time, so an `ask` while the record still holds an
     unanswered one is not put (`a_question_already_waits_text`, journaled `not put`), and
     `post_final_text` places last words that ask as a report then; else `placed_question` has the question placed like a reply (`Editor::reply`,
     `ReplyKind::Question`, `question_reply_text`: `lackey asks: …`, with its
     `QuestionOptions`), the `OpenQuestion` (id `question_id`, `<task>-q<millis>`) goes on the
     record with the task `asking` (`show_waiting_for_the_answer`: the line says `waiting for
     your answer`), and `Editor::ask` waits `ask_timeout_seconds`. `Answered` is the result
     (`the person answered: …`) and the question leaves the record; `NotYet` keeps it there and
     answers `no_answer_yet_text`, so the turn's end parks the task `waiting`; `Dismissed`
     answers `dismissed_text`. The medium (`mediums.rs`, `Ask`) is `question`, `options` (none
     or two to four) and `default`; where to ask and how are not the agent's (R11).
   - `Permission` (and the `permission` tool) → `answer_permission` (`permissions.rs`): the
     writers and `AskUserQuestion` denied with a sentence; a command naming a fenced path denied
     (`fenced_path_named`); a command line allowed always (`AllowedCommands::allows`) passes;
     else the picker, with *Always* only when `always_for` gives a line, and the instruction's
     file and line as `Ask::at`, so an editor with no picker is asked there. The answer is the permission tool's JSON, `{"behavior":"allow","updatedInput":…}`
     or `{"behavior":"deny","message":…}`, with its `CommandVerdict`; the status line says
     `waiting for you: …` while the picker is up, then `running …` or `denied: …`
     (`say_where_the_command_stands`, which journals each as a `tool` entry), and the verdict is
     kept for the stream. Because every command goes through here, `saw` (`follow.rs`) journals
     no command itself: the stream usually shows the call before the question, and the journal
     would say `running ls` for a command still waiting. The status line it sets for such a call
     is `waiting until allowed: ls` (`activity_of`), never `running`.
   - `Edits` → `edits_for_agent` (`feed.rs`): `Editor::edits_since_look` (which moves the look
     to now) as `edits_context_text`, journaled; at `stop` only journaled.
4. **Finish** (`finish.rs`, `finish_task`): the state (`TaskRecord::ends_in` over
   `state_after` in `follow.rs`: `done`,
   or `waiting` when the turn ended well with an `OpenQuestion` on the record; `failed`,
   `stopped`; a gone session is `done` with the note `session gone`; an answer never taken is
   `waiting` again with its question put back and the note `answer not taken: <claude's first
   line>`, and an early end's note carries that line too, `noted_with`), the run's cost
   (`run_cost`: claude's report through `SessionSpend::reported`, or, when the stream's
   `cost_seen` was `UnknownCountedHigh`, through `SessionSpend::reported_at_least`, which
   charges the larger of the report and the high count and keeps the excess in
   `counted_since`; a stop is charged `LiveTask::cost_seen` at `TaskDeps::prices`, which the
   wiring sets to `sorcerer_models::adapters::anthropic::shipped_price` and
   `dearest_shipped_price()` (each of input and output the highest in `PRICES`, computed, not a
   second number); the run's `Pricing` is added to `TaskRecord::pricing`, which `spent_so_far`,
   `done_text` (`spent_text`) and the ended view read; a stop that saw no call, an early
   end or a result with no `total_cost_usd` is charged what was left of `budget_per_task`, each
   through `SessionSpend::estimated`; a gone session and an answer never taken cost nothing:
   `claude` prints `system/init` before it calls a model, so a run with no output spent
   nothing), added to the record's
   `cost_usd` with the run's turns added to `turns`; one ledger errand for the run (product
   `lackey`, verb `task`, the run's cost and seconds), the done message (`done_text` over the
   run's seconds, with `Editor::files_not_saved` for `16 files, 14 not saved`;
   `cap_spent_text`; `session_gone_text`; `answer_not_taken_text`) and `Editor::finished`.
5. **Resume** (`resume.rs`, `resume_task`, through `TaskRunner::resume` or `answer`), when the
   person answers a `waiting` task (`ResumeOrder { task, answer, edits_since }`):
   `refuse_what_cannot_resume` (`ResumeRefused`: no such task, not waiting, `Busy` while any
   record is running or asking, `SessionUnusable` for a session id that is not a `SessionId`,
   the spent day through `refuse_a_spent_day`, `CapSpent` under
   $0.05 left; before the busy check `tasks_no_dead_process_runs` records as
   `after_its_runner_ended` says every running or asking task whose `runner` no longer runs
   (`TaskDeps::process_ended`, core's `platform::process::has_ended`, which says no when `ps`
   or `tasklist` cannot be asked), so a killed `lackey` does not keep answers out for ever; a
   record with no `runner`, or one whose process cannot be looked up, is left: it may be live); a `TaskRequest` as a start's but `Session::Resumed(session_id)`, a budget of
   what is left of `budget_per_task` and the turns left of `max_turns` (at least 1); the first
   message `answer_message_text` (`prompt.rs`, `ResumePlace`: the question, the answer in the
   person's words, `Editor::files_not_saved_named` as the writes Read cannot see, what the
   person did with every file while the task waited (`files_settled_text`: an undo tells the
   agent not to write the same edits again), and the
   person's edits since the stop as diffs when `edits_since` is known, less a fenced file's,
   else "read before you write"); the record `running` again with its question cleared (on a
   `LiveTask::answering` from the answer's time, so the ledger's seconds count the run, and
   with `earlier_seconds` from the record's `seconds_run`, so the line's clock goes on from the
   earlier runs, the wait left out; `finish_task` adds each run's seconds to `seconds_run`), the answer journaled, `before_the_agent`, `Agent::start`. An agent that does
   not start leaves the task waiting. Then it is followed and finished as any task.
6. **Continue** (`start.rs`, `continue_task`, through `TaskRunner::continue_with`), when the
   person takes *do this · continues "…"* (R12): `carried_on` finds the earlier task, which
   must be the one `task_to_continue` picks now in the file the instruction is written in (so
   an offer left from before a later task there, or a command naming a task of another file,
   is refused) with a session that is a `SessionId` (else
   `TaskRefused::CannotContinue`); then the steps of a start (`begin_task`, shared with
   `start_task`) with `Beginning::Continues`: a new record whose `session_id` and
   `session_spend` are the earlier task's and whose `continues` names it, `cost_usd` 0, the
   whole `budget_per_task` and `max_turns`, and `Session::Resumed`, so every flag is passed
   again. Its first run's cost is what the session's total grew by since the session's last
   run, so it has a full cap of its own; the day's cap is checked as at any start.
   `SessionNow::of` reads where the session stands over every task that ran on it (the
   finished task and each task that carried it on): `Gone` when one of them found it gone,
   `HeldByATask` while one of them is not over (a task that waits on its question resumes
   that session and counts from its own record), else `Free` at the spend of the task that
   ran on it last. Only `Free` is carried on; the last task's spend and not the finished
   task's, because a task that carried it on and was then stopped, failed or undone spent on
   the session too, and counted from the older figure that spend would be charged twice and
   taken out of the next task's cap. (Since only the latest task in the instruction's own
   file is carried on, `carried_on` refuses that case first and the finished task is always
   the last on its session; the last task's spend is then its own.) A first run that gets nothing from the agent
   (`begins_on_an_earlier_session` in `follow.rs`: claude says the session is gone, or the
   process ends before its first line) is `Ending::NotContinued`: the task is `failed`, $0 is
   charged (not the rest of the cap an early end is charged), the note is `session gone` or
   `not continued: <claude's first line>`, and the message is `lackey: the earlier task could
   not be continued (…) · nothing was spent · do this as a new task` (`not_continued_text`).

`LiveTask` (`task_deps.rs`) is what the follow loop and the loopback threads share: the record
behind a mutex, when the run started (`run_started`, `run_seconds`), whether the turn spoke, the calls' usage seen (`used`, `cost_seen`), the
person's verdict on each command asked about, what the line is made of (`Shown` in
`showing.rs`: the steps, the activity, the time of the last news, whether the person is waited
for), the `Cancel`. `showing.rs` is the one place that turns these into a `TaskProgress`.
`show_now` builds it and hands it to `Editor::progress` without letting go of `shown`: the
follow loop and a loopback thread both show, and a line read before the other's change could
otherwise reach the editor after it (`thinking` over `waiting for you: ls`).

## The harness: `claude -p` headless

`ClaudeAgent::args` (`claude_agent.rs`), in order: `-p`, `--output-format stream-json`,
`--input-format stream-json`, `--verbose`, `--include-partial-messages`, `--model`, `--max-budget-usd`, `--max-turns`,
`--setting-sources ""` (no project settings, hooks or `CLAUDE.md` reach the child; core's trust
gate stays in front), `--settings` (the two hooks, `PostToolUse` and `Stop`, each `'<lackey>'
hook <event>` (`helper_command`: POSIX single quotes, `'\''` for a quote in the path, since Claude Code runs a hook
through a shell, Git Bash on Windows; `/` in the path on every system); then `permissions`: `deny` holds the five
tools and every fence as `Read(./…)` (from `Fences::patterns`; a `dir/**` fence also as
`Read(./dir)`, each rule once,
and `Read(./link)` with `Read(./link/**)` for each fenced link, from the project's
`FencedLinksCache` given by `with_links_cache`, else a fresh `Fences::fenced_links` walk),
which Claude Code applies to Read, Grep, Glob, `@`-mentions and the file commands it parses
(`cat .env`, `head`, `cp .env x`); `ask` is `ASKED_TOOLS`, `Bash`, `PowerShell` and `Monitor`,
so every command reaches the permission tool, even the ones Claude Code otherwise runs unasked
as read-only; `blockReadsOutsideWorkingDirectories` makes the file tools refuse paths outside
the project), `--mcp-config` (one stdio server, `lackey mcp`; the way back is not in it,
since an argument is readable by any local user through `ps` or `/proc/<pid>/cmdline`: the server
inherits it from `claude`'s environment)
with `--strict-mcp-config`, `--allowedTools` (`ALLOWED_TOOLS`: the mediums, Read, Grep, Glob,
Agent, Task, TodoWrite, WebSearch, WebFetch; never a command tool, since a tool allowed there is
never asked about; naming Grep and Glob also brings them back on macOS and Linux, where Claude
Code otherwise searches through `Bash`), `--permission-prompt-tool mcp__lackey__permission`,
`--append-system-prompt` (`agent_rules`: `EDITOR_RULES`, plus `ON_THE_DISK` from the terminal);
these are `flags`, and a resumed session (`Session::Resumed`) gets all of them again, then
`--resume <id>`. The session file holds the conversation and none of the launch settings
(measured: a resume without `--allowedTools` refused the write the first run was allowed), so
every fence is passed on every run and none depends on what a session remembers;
`a_resumed_session_gets_every_flag_of_a_new_one_and_its_id` (unit) and
`a_resumed_task_passes_resume_and_every_fence_again` (`tests/harness.rs`) fail if one is left
out. `--include-partial-messages` is one of them, so a resumed run's line follows its writing
too (`a_resumed_run_still_asks_for_partial_messages`). The session id stays the same across resumes (measured), and the record keeps the latest.
**The cost arithmetic:** `total_cost_usd` is the whole session's so far, `num_turns` this run's
(measured over four runs: $0.00320, $0.00403, $0.00472, $0.00508), so a run's cost is the
difference rule of `SessionSpend` (`session_spend.rs`); were a later `claude` to report each
run by itself, `CostReported` is the one place to change. The environment drops
`CLAUDECODE`, sets `CLAUDE_CODE_DISABLE_CLAUDE_MDS=1` and the three `LACKEY_*` variables
(`way_back_env`). Every command the agent runs inherits them too, the token included: that is the
agent's own trust (it may call the tools anyway), and the hooks need them there. The
child starts with core's `platform::process::start` (a process group or a job object, so a stop
ends everything it started). The task goes on standard input as one line,
`{"type":"user","message":{"role":"user","content":…}}` (`user_message_line`); a reader thread
turns each output line into events (`PartialStreamReader::events_of`, which falls back to
`events_of_line`) on a channel; the error output is read
whole on a thread of its own (`read_errors`), and when the output ends without a result it is
read for a gone session (`says_the_session_is_gone`), which `next_event` reports as
`SessionGone` before the end, and kept for `error_output`. The gone session's wording is not
measured: if the real `claude` words it otherwise, the run is an answer never taken (the task
waits, $0, claude's words shown; `a_gone_session_claude_words_another_way_leaves_the_task_waiting_in_claudes_words`). No argument holds a newline (npm's `claude.cmd` refuses one) and the line stays under
cmd.exe's 8191 characters (a test pins both).

**The partial messages** (`--include-partial-messages`, measured on claude 2.1.332). The flag
adds `type: "stream_event"` lines that wrap the model's stream: `content_block_start`,
`content_block_delta`, `content_block_stop`, `message_*`. A `content_block_start` whose
`content_block.type` is `tool_use` names the tool (`name`) before any input; each
`content_block_delta` with `delta.type: "input_json_delta"` carries a `partial_json` fragment,
and the fragments joined are the tool's input JSON: for `Write` the path first
(`{"file_path": "…`, spelled out within about four fragments), then `"content": "` growing a few
tokens at a time, about 50 fragments a second, each newline written as `\n`; `lackey`'s own
`write_file` has the keys `path` and `text`, which the reader takes the same way. A thinking
block may come first (index 0), so blocks are told apart by `event.index`; `content_block_stop`
ends one. The events are live: the deltas arrive during the write and the full `assistant` line
only after the last one, so they are the only news in between. The fake `claude`
(`tests/support/fake_claude.rs`) plays these shapes, the path in four fragments and the text in
about a hundred, when it is given the flag. `Composing` reaches the line through
`show_composing` (`showing.rs`) as the activity `writing gen.py` with the detail `(212 lines)`,
which `activity_part` (`status.rs`) puts on the status line, the task's own line and the
`sorcerer/task` view's `text` alike;
the full call replaces it. `system/status: requesting` is `Thinking`, shown as `thinking`.

`lackey mcp` (`mcp_server.rs`) is JSON-RPC 2.0 a line: `initialize` is answered at once
(the agent waits at most 30 s), `tools/list` from `tool_definitions`, `tools/call` as one
loopback `Tool` request answered as one text block with `isError`. `lackey hook <event>`
(`cli/hook.rs` reads claude's hook JSON from its input; `hooks.rs`, `hook_output`) asks for
`Edits`, with the `FileRead` when the tool was a `Read`, and prints
`{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":…}}`, or nothing; it
always exits 0. The `Stop` hook prints nothing: a stop's only way to say more is to refuse the
stop, and a task that should go on is a new instruction.

**A server that has ended.** `claude` runs in a process group (a job object on Windows) of its
own, so killing `lackey lsp` does not kill it. Its helpers notice instead: `HelperWay::ask`
(`helper_way.rs`) answers `ServerAnswer::Gone` when the loopback port refuses the connection
(nothing listens there any more). `ask_loopback` connects through the platform adapter's
`connect_local`, so the refusal comes at once on Windows too, where a plain connect retries for
about two seconds first (the harness test once took 6 s there: three helper calls at 2 s each).
`serve_mcp` then fails the call with `SERVER_GONE` and exits,
so every later `mcp__lackey__*` call fails at once; `hook_output` prints
`{"continue":false,"stopReason":…}`, which ends the agent's work after the tool call it follows
(confirmed on `claude` 2.1.331 under `-p`: after a `Read` the hook stopped, no second call, the
result came at once). The agent's input is the dead server's pipe, so it is closed too, and
`claude` exits once its turn is over. Only a turn with no tool call at all could still spend, and
the spend cap bounds it. Any other failure to connect (a timeout, a reset) stays an error reply:
the server may only be busy. Tying the child's life to the server directly was not done: the
Windows job object `process-wrap` makes has no kill-on-close flag, and nothing on Unix ends a
process group when its parent dies without code per platform.

### Fences against the real `claude`

Measured with `claude` 2.1.331 on haiku, on a copy of the bistro demo with a canary in `.env`
and in a `not_evidence` directory (report: the secrets-gap report of 2026-11-26 in the
notes). Without the `ask` rule Claude Code ran its read-only commands unasked, and `grep -r KEY
.`, `grep -rh`, `rg --hidden`, `git grep`, `git show HEAD:.env`, `git log -p` and `cat s*/keys.txt`
printed the canary; the deny rules alone stopped `cat .env`, `head`, `tail`, `base64 -i`, `sort`,
`cat < .env`, `cp .env …`, Read, Grep, Glob and `@.env`. A bare `Read` in `--allowedTools` also
let Read open any file outside the project. With the `ask` rule and the outside-read block,
every command reached the permission tool and nothing printed a canary.

`answer_permission` (`usecases/run_task/permissions.rs`) refuses a command that names a fenced
path before it asks or checks the always list (`fenced_path_named`, over
`domain::permissions::words_naming_paths`, which splits at spaces, quotes, operators, `:` and
`=`): a fenced file, or a directory all of whose contents are fenced. *Always* remembers the
exact command line and is never offered for a tree reader, a glob or a chain, so only a command
the person allowed once, or the exact line they allowed always, can read a fenced file without
naming it. `json_permissions.rs` migrates a version 1 file on first read
(`CommandPrefixes::migrated`: bare program names and tree readers dropped). Claude Code's
sandbox would stop that at the system level on macOS and Linux (measured: `grep -r` and `rg` got
"Operation not permitted" on the fenced paths), but it is not on: it has no native Windows
support, and with `.git` fenced and writes outside the project refused, `git status` and `uv run
pytest` (its cache in `~/.cache/uv`) failed under it.

`tests/harness.rs` pins this: the fake `claude` runs `cat`, `grep`, `git`, … unasked unless
`permissions.ask` names `Bash`, as the real one does, and
`every_command_reaches_the_permission_tool_and_every_fence_is_a_deny_rule` checks every command
reached the permission tool, the `ask`, block and deny rules, and that no flag widens
permissions. `a_command_naming_a_fenced_path_is_refused_even_when_allowed_always`
(`tests/run_task.rs`) pins the refusal; `a_search_allowed_always_does_not_let_a_recursive_search_run`
(harness) and `allowing_a_search_always_does_not_allow_a_recursive_one` and
`a_version_1_grant_of_a_bare_program_no_longer_lets_it_run` (`run_task.rs`) pin the exact lines.

**Seen working against the real `claude`** (2.1.331, haiku; the tests run the fake): the stdin
framing of `--input-format stream-json`, the permission tool's input (`tool_name`, `input`) and
its answer obeyed, the MCP tools, the cost and session in `result`; and, on 2026-11-26, the
`PostToolUse` hook given inline through `--settings` under `-p`: a line added to a file the task
had written reached the agent after its next tool call (the journal's *edits fed*), and the MCP
server found the way back in the environment it inherited, with no `env` in `--mcp-config`.

## The server

`adapters/lsp/lackey_server.rs`: `serve(connection, ServerConfig)` plugs `LackeyServer`
into the host as a product that tracks text. `ServerConfig` (`server_config.rs`): `open`,
`cache`, `trust`, `clock`, `agent` (`WireAgent`), `decider` (`WireDecider`: Jev for the project,
recording under `lackey` and the verb it is given, `decide` for triage and `place` for
placement, or none), `researcher` (`WireResearcher`), `idle` (1.5 s; the tests
use 50 ms). The shared `Server` (`server_state.rs`) holds the client, the root, the `Jobs`, the
last looks, `.git/HEAD`, the runner, each running task's looks, files written (`writing`, a
`ShownFile` each) and progress line, the running task itself (`live_task`), the finished tasks
still marked (`ShownTask`), the agent's marks, the pending questions, and the task's view
(`viewed`, `task_sends`, below).
`trusted_project` opens the project afresh at every look (config edits need no restart) and,
untrusted, says `NOT_TRUSTED` once and does nothing.

**The two clocks** (`watch.rs`). `opened` starts a file's look at its saved text (`look_from_open`): when the buffer is not the disk (the person typed while the editor was still starting the server, which VS Code does without waiting, or the editor restored an unsaved buffer) the look is the disk's and a `look_at` is submitted as if they had typed, so those edits are triaged too; a file not on the disk starts at its text now. `changed` submits `look_at` under `idle:<path>`; `saved` cancels
it, then runs `look_at` and `answer_on_save` under `save:<path>`. `look_at` takes the text now,
swaps it for the last look, and (unless `head_moved`, which resets every look) runs `triage`
(`regions.rs`, building `TriageDeps` over `GrammarSyntax`, `JsonRegionStore`, a `GitSession`
over the disk view and the project's fences, the ledger and the decider) on the change, then
`publish`. In `triage_change`, `asked_of_jev` gathers the session once a look, makes
`latest_change` from the look's two texts, and asks each region with its `context_of`. A task's own `write_file` moves the look
(`looked_at_own_edit`), so its edits are never triaged as the person's. Edits the other
servers land are told apart through the host's `tool_edits` note: `triage` reads
`lines_tools_landed` for the file into `Look::landed_by_tools`, and `persons_changed_lines`
leaves those lines out (with moved lines, reflows and blank lines, which is what
format-on-save makes). `answer_on_save` builds
`AnswerDeps` (the researcher over core's `FilesView` of the disk, which the save just wrote, and
a `LineWatch` as its `ReplyWatch` port, `ports/reply_watch.rs`), then `place_answers`
(`placed.rs`) places each answer (R4): `place_answer` builds the `ReplyToPlace` (`asked_text`,
`asked_in_of`, `around_text`), the `InlineFit` (`inline_fit`: the editor applies edits and
`comment_fit` passes) and `PlaceDeps` with an `AnswerPlaces` (the `ReplyPlaces` port over the
server: `write_inline` → `write_under`, one `land_text` edit of `inline_block` put in with
`text_with_block`; `land_text` sends the edit at the version of the buffer it was made from and
waits for the editor's answer (`Landed`, up to `APPLIED_WITHIN`), so an edit the editor refuses
because the person typed in between leaves the reply `WaitsOnItsMark`, never recorded as
written; `write_note` → `NotesDir::write_reply` and `open_note`, which sends
`sorcerer/note` so the note opens beside with the cursor left where it was), calls
`place_reply` and keeps the `Placed` on the record's reply; a `JevWindow::Exceeded` is told once
a session by `say_when_jev_cannot_read` (`REPLY_TOO_LARGE`), for answers and task replies alike. Each answer is placed by
`place_once`, which holds `Server::placing` and reads the record again first
(`waits_to_be_placed`): the overrules and *Dismiss* hold the same lock, so a click made between
an answer being stored and placed cannot place it a second time, and a dismissal made then is
not undone. An answer whose question is no longer in the file as asked (changed during the
research) is `InlineFit::DoesNotFit`, so Jev's answer sends it to a note. `answer_saved`
(`usecases/answer_regions.rs`) tells the watch `begins` before each call (`false` when that
region is already being answered, by an earlier save's job still running: `Jobs` runs two
`save:<path>` jobs at once) and `ends` after its reply is stored, and re-reads the record
(`still_waiting`) before calling, so a save that found it waiting while another answered it
spends nothing. A `Failed` reply still `waits_for_a_reply`, so the next save asks again.

**What is being worked on** (`working.rs`): `Server::working` maps a key (a task's id, a
region's id) to a `WorkingOn`: its `WorkingPlace` (file, line, text) and, for an answer or a
check, its own `WorkDone` status line (`researching: <the question>`). A task has two places:
its home, under `<task>`, at the instruction's line, whose text `work_says` changes, and
`at`, under `<task>:at` (`writing_key`), where a write landed, which `work_writes_at` creates
and moves; so the mark never leaves the instruction line. Each `WorkingOn` keeps the file's
text its line counts in, and every `didChange` (`LackeyServer::changed` →
`work_follows_edit`, `WorkingOn::follow`, `sorcerer_lsp::line_edits::line_after_edit`) moves
each place in that file by the lines added or removed above it: the person's typing and the
task's own `applyEdit`s alike. `work_begins`, `work_says`, `work_writes_at`,
`work_follows_edit` and `work_ends` (which removes both) change the map and send every place at once with the host's
`Client::show_working_each` (`sorcerer/working`, each place with its own text), so a question
answered while a task runs keeps both lines. `send_working` reads the places and sends them
without letting go of the lock (`send_newest`, `server_state.rs`): the main thread follows an
edit while the task's thread writes, and a list read before the other thread's change could
otherwise be sent after it, leaving the editor with a stale list. `LineWatch` draws `⟳ lackey: researching…` (a
claim: `checking…`) on the region's `asked_line`; `start_task` draws `⟳ lackey: working…` on the
instruction's line (`order_of_region` sets `TaskOrder::line` to the region's `asked_line`, so a
task's record names that line too) from the moment the task is live (`TASK_WORKING`, ended again when its agent
fails to start), `LspEditor::progress` sets the home text to `home_text` (`⟳ lackey: 5 of 16 · reading
booking.py · $0.61 · 4m12s`; the title is the status line's), `write_for_task` draws `⟳ lackey:
writing…` at the first changed line as the second place, and `task_finished` ends both.

**The marks** (`publisher.rs`): one publish per file joins the regions' marks
(`region_mark`, by `reply_mark`: an answer written below a Hint, `answered_below_text`; one in
a note Information naming it and how to open it, by the editor's key from
`initializationOptions.keys.openAnswer` (`Client::key_for`, `open_answer_hint`),
`answered_in_text`; one waiting (no Jev) or a verdict Information with its cost and time
(`reply_text`, a long answer its first sentence), the citations as `relatedInformation`, else
in the message; a failed one a Warning saying why and `save to ask again` (`failed_text`);
an instruction a Hint with the offer's price; a question or claim not yet answered a Hint saying it is
answered or checked at save (`question_at_save_text`, `claim_at_save_text`), unless its answer is running
(`answer_is_running`: the key is in `working`; `LineWatch::begins` publishes so the hint goes at once); an
offer inside a larger offering region, a comment inside a stub, is not drawn:
`inside_another_offer`), the
finished tasks' (`task_marks`, code `task`, `data.task`; the file whose relative path is the
record's `file` gets the count, the others `other file`), the agent's (`said_marks`), the
permission choices waiting on a line (`ask_marks`), the agent's questions (`question_marks`:
`lackey waits for your answer: type it below, or pick one` in the warning colour on the
question's lines, `waits_text`, the question itself when it waits on its mark; the hint
`your answer · <sendAnswer key> sends it` on the typed answer) and a task's replies on their instruction's line, where
`instruction_lines` finds it now (`task_reply_marks`, `data.reply`: a faint `said below`,
`said in <note> · <key> opens it`, or `lackey said more: …` for one that waits). A mark's message never starts with `lackey: `: the editor prints the source `lackey` before it, so the prefix would show twice (sorcerer.nvim turns the source on for lackey's marks). Ranges end at the end of the last line (`lines_of`, UTF-16).

**The actions** (`commands.rs`): `code_actions` gives, per line, the found regions' actions
once (`regions_actions`: the offer of the offering region spanning the most lines while no task
runs, *Show code* of the first answered region and what moves its answer
(`placement_actions`: in a note *Open the answer* and *Put inline*, written below *Move to a
note*, waiting both), one *Dismiss* and the four labels carrying every region's id:
`lackey.dismiss [ids…]`, `lackey.label [word, ids…]`), the permission choices on a line
(`ask_actions`), the agent's questions' (`question_actions`: on the question's lines an action
per option and its default, `option_actions`, `lackey.answerQuestion [id, text]`, the moves of
`placement_actions` and *Dismiss* (`lackey.dismissQuestion`); *send this answer*
(`lackey.sendAnswer [id]`) on the question and the typed answer once something is typed; on
those lines the regions' *do this* and *Dismiss* are left out, so the do-this key can only
send the answer and the dismiss key has one action),
*Go to lackey's question* (`lackey.goToQuestion`) on every line while a question waits, a task's reply's (`task_reply_actions`: the same `placement_actions` by where it
is, and *Dismiss what lackey said*, a title of its own so the dismiss key still means the
region), a marked task's *Show diff*, *Undo this task*, *Keep this task* (`keep_title`), *Show journal*, and
*Stop this task* and *Show journal* while one runs. An instruction's offer is
`offer_actions`: by its `MayContinue::offer`, *do this* alone, or *do this: “…” · continues “…”*
(`lackey.continue [region, earlier task]` → `continue_region` (`tasks.rs`) → `start_task` with
`TaskBegins::Continues` → `TaskRunner::continue_with`) and *do this as a new task* beside it,
or only *as a new task* saying `continuing needs Jev`; `publisher.rs`'s `offer_mark` (which builds no text: `offer_mark_text`, with the keys the editor named) says the
same on the line. A region Jev took for the answer to a question still open
(`answer_it_offers`, `continuing.rs` in the server) offers *send this as your answer to "…"*
(`lackey.sendAsAnswer [region, question]` → `send_region_as_answer` → `answer_question`, the
path an option takes) in place of *do this*, and its mark says it reads as the answer; nothing
sends it but the action. Such a region (`RegionRecord::was_taken_for_an_answer`) never offers a
task and is never answered or checked on save, also once its question is closed, when it has
no mark: Jev often calls an answer (`# keep the table as it is`) an instruction as well. `continuing.rs` also gives triage its `TasksNow` (`tasks_now`) and
the talk lines (`talk_in`: each question's lines and its typed answer, open or sent). `execute` routes the
twenty `lackey.*` commands (`lackey.taskState` is asked by an editor, never offered on a line); the slow ones
(*do this*, *Dismiss*, a label, the overrules) go to a thread. `lackey.putInline` and
`lackey.moveToNote` run `overrule_placement` (`placed.rs`): an inline answer is taken out
first (`take_out_inline`, only when the text below the question is still `written`, by
`text_without_block`; `TakenOut::NotNow` when the file is not open or the editor refuses the
edit, and then nothing moves and the person is told to try again), the reply is written where
the person said (`write_as`), the record keeps the new place and `label_placement` writes the
`labels.jsonl` line; an id that is no region is a task's reply (`overrule_task_reply`: the
`KeptReply` is taken from `Server::task_replies` while it moves, `task_reply_moved` takes its
inline text out and writes it with `write_as`, and `label_task_reply` writes the label on the
instruction's region, found by `task_region`). *Dismiss* takes an inline answer out too, and
with a reply's id runs `dismiss_task_reply`; *Open the answer* with one runs `open_task_reply`. An answer goes in as a comment in the language's `CommentMarks` (`answer_as_comment`: each
line behind a line comment's mark, or one closed comment around the whole answer), or as a
paragraph for a `Prose` region or a file whose language has no comments.

**A task from the editor** (`tasks.rs`). `do_region` makes a `TaskOrder` (the region's text, its
place now, the open files' unsaved edits) and `start_task`, holding `Server::runner` from the
check to the start (so two *do this* at once start one task), refuses a second task, builds a
`TaskRunner` over `task_deps` with an `LspEditor` (`editor_port.rs`, holding the server weakly),
starts it with `TaskRunner::start_with`, giving it its first look (every open file's text now, `open_texts`) before its agent starts, and follows it on a
thread. `open_texts` keeps only the files `Server::may_send_under` passes (inside the project,
not `.sorcerer/` but its notes, nor `.git/` (`Server::relative`), allowed by the project's `Fences`, opened afresh; none when they do
not open), so neither the first look, the unsaved edits nor the hook's diffs carry a fenced
buffer or a journal open in the editor; `triage` and `answer_on_save` skip a fenced file
(`Server::may_send`). `LspEditor`:

- `write_file` → `write_for_task`: refused when the editor cannot apply edits (or create a
  file); refused or `MovedOn` when the file (`Server::file_held`: the buffer, else
  `file_on_disk`) is not the `expected` one (`not_as_expected`); `MovedOn` when it is not what
  the task last looked at (`moved_since_task_looked`). A buffer with unsaved edits the agent
  never saw needs no check of its own here: the use case lands a `write_file` only over a text
  the agent read whole or wrote, and an `edit_file` is made from the buffer's text itself.
  Then one `workspace/applyEdit` built by the host's
  `landing::workspace_edit` at the buffer's version (checked with `moved_on`), waiting up to
  10 s for the answer and 3 s for the editor to report the text (`wait_until_reported`; Neovim
  answers first). Texts are compared with the host's `same_text`, so a final newline the
  editor adds (Neovim's `eol`) or its line endings are not the person's edit, here, in
  `edits_since_task_looked` and in `undo_of`. The edit goes out through
  `Client::apply_tool_edit`, noted as a tool's. The task's look and the server's look move to the new text, the file goes
  into the task's list (`task_wrote`: a `ShownFile::first_written`, or `written_again`, which
  keeps the text before the first write and makes the file unsaved again), and
  `work_writes_at` draws `⟳ lackey: writing…` at the first changed line. A write that landed
  sends the task's view (`task_changed`).
- `edits_since_look` → `edits_since_task_looked`: each open file against the task's look, the
  look moved to now.
- `ask` → `ask_question` (`asks.rs`): the question, placed already, becomes a `PendingAsk`
  (the task, the `OpenQuestion`, `AgentWaits::Live` with the channel the answer goes down) in
  `Server::questions`; its marks are drawn, the task's view told, and `asks_text` said
  (`lackey asks (<title>): … · <goToQuestion key> to answer`). `AgentWaits` is where the
  question stands, and every change of it is made under the hold of `Server::questions`, so a
  word of the person's goes one way, once: `Live` (the agent's `ask` call waits), `RunsOn`
  (the wait is over, the run goes on), `Held` (an answer or a dismissal that came while the
  run went on), `Parked` (the task waits) and `Answered` (kept until the task ends, for R10).
  After the wait `agent_stopped_waiting` takes the hold and then looks once more in the
  channel, so an answer sent in the moment the wait ran out is still the call's result. Where a question is now is `question_lines`: an inline one by its `written` block
  (`block_span`, nearest the instruction), a noted one by `note_question_block` (`## lackey
  asks`, the question), one that waits on its mark on the instruction's first line. The
  answer is `typed_answer` → `answer_lines_under`, the rule of position in its two forms
  (`AnswerForm::Inline` with the file's comment marks or none in prose: the lines right under,
  up to a blank or code line, marks taken off; `AnswerForm::InNote`: everything to the next
  `## lackey asks`, without lackey's own entries added there since: `TaskPlaces::write_note`
  tells `said_in_the_note`, `PendingAsk::said_after`, `lines_without_blocks`; the server's
  memory only, so not known after a restart). `edits_since_task_looked` passes each edit
  through `edit_without_conversation`: an edit to the note a question of the task is in is not
  told, and an inline question and the answer under it (`text_without_talk`) are left out of
  both texts, so the agent gets the answer as the answer and never as an edit to keep. An option (`answer_question`) or the typed text (`send_typed_answer`,
  with the lines it was typed on, `SentAnswer`) goes through `answer_sent` → `word_taken`, which
  closes the question in the same hold: to the live wait; or held (`answer_held_text`) until
  `task_parked_on_its_question`, which `LspEditor::finished` calls for a task that ended
  `waiting`, resumes the task with it (and opens again a question whose answer the agent never
  took, `Ending::AnswerNotTaken`); else `resume_with_answer` → `Server::resume_task` (`tasks.rs`): a runner
  as for *do this*, `TaskRunner::resume_with` with the person's edits since the task parked
  (`edits_since_parked`: a waiting task keeps its looks at `task_finished`), its line working
  again, and its view's files starting from the shown task's (the first run's); refused, it
  is said and the question is open again (`question_open_again`). `dismiss_question` goes the
  same way (`word_taken`): it ends a live wait with `Dismissed`, is held while the run goes on,
  or records a parked task `done` (`parked_question_dismissed`, `waiting_task_ended_done`,
  `task_settled_done`).
  `go_to_question` shows the question's file with the cursor on an empty answer line under it
  (`answer_line_ready`, `empty_answer_line`: `# ` at the question's indentation in code, put
  in with `land_text`). `overrule_question` moves a question (*Put inline*, *Move to a note*)
  and a parked task's record follows (`parked_question_moved`). At `task_finished`, any end
  but `waiting` runs `take_out_questions_of` (R10: an inline question leaves a code file with
  the lines that were sent as its answer, `take_out_question` → `text_without_question`,
  `PendingAsk::sent_lines`, found by `block_span` nearest the instruction even when the
  question's own line is gone; lines typed and never sent, and anything added under the answer
  since, stay; the task's own texts of the file follow, `task_file_now`
  and `task_file_before_without`, so its undo and diff hold no conversation; a held answer
  whose task never parked is said not sent, `answer_not_sent_text`; a task whose session was
  gone, `SESSION_GONE_NOTE`, keeps its question and answer); a waiting task's done message gains `· <key> to answer`. At the server's
  start `questions_left_waiting` puts every waiting task's question up again.
  `with_questions_kept`, called by `write_for_task`, keeps an open inline question in the
  agent's text when the agent's write would drop it.
- `ask_permission` → `Server::ask_permission` (`asks.rs`): in the picker (`Client::ask`); an
  editor that cannot show the picker (an error reply, `Answer::Unsupported`) gets it on the
  instruction's line (a `PendingChoice`, its mark, a `say`, one code action per option,
  `lackey.answer` sends the pick down a channel). A question of several lines is cut by `Question` (`asks.rs`): the
  picker and the `say` show its first line (the picker's question said whole first), the mark's
  message is the first line then the rest, for the hover. A line question's id is
  `<task>-<n>` from the `asks_put` counter, never reused.
- `mark` keeps a `SaidMark`; `ghost` sends `sorcerer/ghost` to an editor that handles it
  (`Client::notify_sorcerer`), else a message.
- `reply` → `place_task_reply` (`placed.rs`): the reply placed like an answer, with a
  `TaskPlaces` (`write_inline` under the instruction's lines, found by `instruction_lines`;
  as a comment unless the instruction's region is prose, `task_marks_of`;
  a question without its origin line; `write_under_lines` gives back the text before and after
  (`WrittenUnder`), the task's look at the file moves to the text after (`task_look_moves`, not
  the editor's text, which may not have reported the edit yet), and the live task is told
  (`Server::lackey_wrote_for_task`, `LiveTask::changed_by_lackey`): when the agent had seen the
  text before whole, the text with lackey's lines counts as written, so its next `write_file`
  there may land;
  `write_note` → `NotesDir::add_task_reply`, the task's one note (a question under `## lackey
  asks`), or, when the note is open
  with typing not saved (`unsaved_note`), one `land_text` edit adding `task_note_entry` to the
  buffer and leaving the file alone; then `open_note`, which sends `sorcerer/note`, else
  `show_document`), the origin `task <id>`. A report (not a question, which the record keeps) is kept with its place in
  `Server::task_replies` (`TaskReplies`, `KeptReply`, ids `<task>-reply-<n>`) for its mark and
  its actions; they are in memory only, so a server that restarts forgets them (the journal
  keeps the text). The runner's `TaskDeps::decider` is Jev under `place`, for the final text.
- `progress` sets the home text to `home_text` and starts the task's `WorkDone` and reports
  `status_text` on it; once the task's place is gone (`work_says` answers `false`) it does
  nothing, so a helper's report that comes after the end starts no status line that would never
  end; then it keeps the progress for the task's view and sends it (`task_progressed`).
  `journal_entry` → `task_journaled`: the entry, stamped with the seconds since the task
  started, joins the view's `JournalLines`, and the view is sent. `files_not_saved` →
  `count_unsaved`, and `files_not_saved_named` → `unsaved_named`: the task's files
  (`files_of_task`: the running list, else the finished task's) whose `saved` is
  `FileSaved::Unsaved` (written by the task and neither saved nor closed since; a file the editor
  never reported counts as unsaved, as it is);
  `finished` → `task_finished`: `work_ends`, then the progress line ends (that order, under
  the `progress` lock `progress` holds, is what keeps a late report out), the task's
  `writing` list becomes its `ShownTask` and its marks are published, the view is sent once
  more as ended (`task_view_ends`), then the done message, once: it is the person's cue to look
  at the marks.

*Show diff* sends `sorcerer/showDiff { uri, before, title }` (else shows the journal's
before-file). *Undo this task* plans each file with the host's `undo_of` (from
`versioned_text_now`), sends the undoable ones as one `undo_edit` and, once applied, records
`undone` (`record_files_settled`) and names the files left alone. *Keep this task* (`keep_task.rs`) is
`lackey.keep [task]`: `KeepPlan::of` sorts the task's files (`files_of_task`) into those to save
(`FileSaved::Unsaved`) and those lost (`ClosedUnsaved`); the first go to the editor as
`sorcerer/save { uris }` (`ask_to_save`), or, for an editor that does not list `save`, as a message
naming them; the second are named as lost (`lost_text`) and are never sent. The action's title
counts both (`KeepPlan::title`). Keeping records nothing and saves nothing: the editor's saves come
back as `didSave` and go through `keep_on_save`, like any save, so a task that waits on its
question is not ended by its own *Keep*. `keep_on_save` marks a saved
file saved (`ShownFile::saved`) in a running task's list and in the finished tasks', settles it in
a finished task's and records `kept` once every file is (`record_files_settled`: a task waiting on
its question stays `waiting`, so only an answer, a dismiss or a stop ends a wait). Both go
through `Server::files_settled`: a task that is over leaves `shown`; a waiting one stays there
with its files settled and its record updated, so `task_view` still shows it waiting and
`ShownTask::settles_now` does not record it twice; each task
touched has its view sent again, a kept or undone one once more with that state
(`task_view_settled`). `file_closed`
(the host's `closed`) marks a file whose task write was not saved `FileSaved::ClosedUnsaved`
(`ShownFile::closed`, through `lost_on_close`): the write is gone, so it is no longer counted
as not saved and a task buffer has nothing to save there; the next write of the task makes it
`Unsaved` again; each task touched has its view sent. At start, `interrupt_what_was_left_running` records any
task still `running` or `asking` as `interrupted`.

**The task's view** (`task_state.rs`): an editor that lists `sorcerer/task` in
`initializationOptions.handles` is sent the task's whole state, so it can draw a corner line, a
status bar and a task buffer with no wording of its own. `task_view` is the running task
(`live_task`), else the last finished one that waits on its question or has a file still
marked, else none; `view_from`
builds it from the record, the files (`file_view_of`: the uri, the first changed line, the
lines added and taken, `saved`, `new`), this run's start (`LiveTask::run_started`), what the task said last (`ViewedTask`: its
`TaskProgress`, its `JournalLines`, its done message; a finished task keeps its own in `ShownTask::viewed`, built by `viewed_at_end`, so the view of one that is not the last the server heard, sent when its file is saved, still has them), the instruction's line (`home_of`: where
the task's mark is now, else where it was asked) and a question pending on a line
(`question_of`), else, for a task parked on its question, the record's question at the
instruction's line (`QuestionView::parked` in `domain/task_view.rs`). A `waiting` task stands `waitingForAnswer` and its text is what its run's end
said, as an ended one's is its done message. It is sent on each change (`task_changed`), at
most once in `ServerConfig::task_view_every` (`TASK_VIEW_EVERY`, 250 ms: four times a second):
`TaskSends::turn` answers `Now`, `After(wait)` (a thread sends the view as it is then) or
`AlreadyWaiting`, and the send happens under the `task_sends` lock, so a waiting send never
lands after the one that says the task ended. `lackey.taskState` answers `task_view` (or
`null`), for a task buffer opened cold. The message:

```json
{ "task": "t3f9a01c2", "title": "rename Order to Purchase",
  "state": "running",          // running | asking | waiting | done | failed | stopped | interrupted | undone | kept
  "standing": "working",       // working | waitingForAnswer | waitingForPermission | quiet | ended
  "text": "5 of 16 · writing invoice.py (212 lines) · $0.61",   // ended: the done message
  "startedAt": "2026-12-03T22:14:05Z", "earlierSeconds": 0,     // this run; the earlier runs
  "spentUsd": 0.61, "capUsd": 2.0,
  "pricing": "known",          // known | unknownCountedHigh (the line's while the agent runs; the record's once ended)
  "home": { "uri": "file:///p/models/order.py", "line": 11 },  // lines from 0
  "steps": [ { "text": "models/order.py", "state": "done" } ], // waiting | doing | done; [] with no list
  "question": null,            // or { "text", "uri", "line", "inNote" }
  "files": [ { "uri": "…", "relative": "models/order.py", "line": 12,
               "added": 12, "taken": 12, "saved": "unsaved", "new": false } ],  // saved | unsaved | closedUnsaved
  "journal": [ { "seconds": 242, "kind": "said", "text": "Now the billing package." } ] }
```

The server writes every sentence but two; a client adds the clock, the colours, and in its
header the spend against the cap (`$0.61 of $2.00`), followed by `(price unknown, counted high)`
when `pricing` is `unknownCountedHigh` (`spendText` in `taskView.ts`, `spend_text` in
sorcerer.nvim's `task_buffer.lua`). The clock is
`earlierSeconds` plus the time since `startedAt` while the agent runs (`state` is `running` or
`asking`); otherwise `earlierSeconds` alone, which then holds every run's seconds, standing still. `journal` is every entry (`said`, `step done`,
`tool`, the final text), oldest first, with no cap: a client folds what does not fit; the journal file holds the same and more. A client that does not list
`sorcerer/task` loses nothing it had: the progress line and the home mark say the same.

## The editor clients

The server sends `sorcerer/ghost`, `sorcerer/note`, `sorcerer/showDiff`, `sorcerer/task` and
`sorcerer/save` (the files *Keep this task* asks to be saved) only
to a client that lists them in `initializationOptions.handles` (`Client::notify_sorcerer`);
every other client gets the fallbacks above (for `sorcerer/task`, the progress line and the
home mark). Both clients also set `drawsWorking`, run the server's code
actions from keys by title, and leave marks, the picker, edits and progress to the editor.

**Neovim** (sorcerer.nvim, `lua/sorcerer/lackey.lua`): `client_config` adds the handlers to
`working.lua`'s config and tells the server the open-answer key (`init_options.keys`); `attach` starts the server with `debounce_text_changes = 0` on every
file buffer under the project root; `ghost` draws `virt_lines` extmarks (cleared on
`TextChanged` of that line), `note` `vsplit`s, `show_diff` opens a tab with a scratch buffer of
the before-text and the live buffer, both `diffthis`; `save` writes each listed buffer that is
loaded and has unsaved text (`M.save`, `:update` inside `nvim_buf_call`) and no other. The keys are in `lua/sorcerer/keys.lua`
(the `<leader>ml` group, with do this and stop also right under `<leader>m`; `lackey_task`,
`<leader>mlt`, runs `show_task`, which is `task_buffer.open`; see `task_buffer.lua` below). `corner.lua` draws `sorcerer/task` as the corner line: one float
(`relative = "editor"`, anchor `SE` above the command line and the last status line,
`focusable = false`, `style = "minimal"`), its text
`M.text` (the title, the server's `text`, the clock from `startedAt` and `earlierSeconds` by the
civil-calendar rule, ticking only while the agent runs, the key), cut on the left to `columns`, redrawn on each message, once a
second by its own `vim.uv` timer and on `VimResized`; `SorcererCornerWaiting` on
`waitingForAnswer`; closed on `ended` and when the server exits; `working.corner = false` turns
it off; a click on it opens the task buffer: a float that never takes the focus never reaches
a mapping on its own buffer, and `getmousepos()` names the window under it, so `watch_clicks`
(a `vim.on_key` watcher) compares each `<LeftMouse>`'s screen cell with the float's
(`mouse_on_line`); and `corner.clock` / `corner.clock_text` are the clock the
task buffer's header shares.

`task_buffer.lua` is the task buffer: a read-only scratch buffer `lackey://task` in a split
at the bottom, as high as its text or half the editor. `open` asks `lackey.taskState` (`null`
says `lackey: no task`) and `show`s the reply; the `sorcerer/task` handler in `lackey.lua`
passes every message to `update`, which redraws only while the window is open (`takes_the_place`: another task's view, an older one ended or one parked on its question,
does not replace a task whose agent runs, and an ended one does not replace a task still going). `layout_of` builds
the lines from the view alone (`add_steps`, `add_question`, `add_files`, `add_journal`), each
row with a `key` (`file:<uri>`, `step:<text><n>`, `question`) that `draw` uses to keep the
cursor on the same file or step. Nothing is cut: what does not fit is a manual fold made
after each draw (`fold_in_window`), closed unless the person opened it (`remember_open_folds`):
the waiting steps after the next one, and the journal entries beyond what the window's height
leaves (`add_journal`'s `room`); `foldtext` reads the fold's text from the layout. The keys
are buffer-local (`bind_keys`): `<CR>` and `a` open a file in the work window, `d`, `J` and `x`
run `lackey.showDiff`, `lackey.journal` and `lackey.stop` with the task's id (and the file's
path) through `keys.run_command`, `s` and `S` pass the files whose `saved` is `unsaved` to
`lackey.save`, the `sorcerer/save` handler *Keep this task* uses, so both write the same
buffers (loaded, with unsaved text; an ordinary `:update`, so the server sees `didSave`); a
`closedUnsaved` file has no buffer, and `s` says so. A timer ticks only the header's clock once a second while
the task's state is `running` or `asking`.
`working.lua` (shared with scry and conjure) spins a leading `⟳` through braille frames: one
`vim.uv` timer (`keep_timer`, 90 ms) runs while any client has a mark drawn, and each `tick`
rewrites, by extmark id, only the marks in buffers a window shows; `working.animate = false`
stops it.

**VS Code** (`editors/vscode/lackey/`). `src/extension.ts` starts one `lackey lsp` per
workspace folder (`startFor`, every file under the folder) with `initializationOptions: {
drawsWorking: true, handles: [...], keys: keysByName(KEYS) }` (the `ctrl+m l o` chord as
`openAnswer`, so a long answer's mark names it). VS Code's client holds a whole-text `didChange` back up
to 250 ms (the server's sync is `Full`); the `didChange` middleware follows each change with the
notification `$/lackey/sendEditsNow`, which the server ignores but which makes the client
send the pending change first, as Neovim's `debounce_text_changes = 0` does. The handlers:
`Ghosts` (`src/ghosts.ts`) draws each ghost as an `after` decoration on its line in the theme's
`editorGhostText.foreground`, the lines on hover, and moves or drops it on
`onDidChangeTextDocument` with the pure `afterChanges` (`src/ghost.ts`); `openBeside` shows a
note in `ViewColumn.Beside` with `preserveFocus`; `BeforeTexts` (`src/showDiff.ts`) is the
`lackey-before` content provider and runs `vscode.diff` of a before-URI (the file's path,
a fresh query per diff) against the live file; `sorcerer/save` runs `saveListed` (`src/save.ts`, over the pure `parseSave`),
which calls `document.save()` on each open document whose uri is listed and no other. `TaskBar` (`src/taskBar.ts`) says the running
task in the shared `Working`'s status-bar item (`say`), from `sorcerer/task` read by the pure
`parseTask` and `taskStatusText` (`src/taskStatus.ts`: the title, the server's `text`, the clock
from `startedAt` and `earlierSeconds`, ticking only while the agent runs), ticks it once a second with its own `setInterval`, in
`statusBarItem.warningBackground` on `waitingForAnswer`, a click runs `lackey.task.show` (the task view); on `ended`, or when the server stops, the item goes back to the units.
`TaskTreeView` (`src/taskTreeView.ts`) is the task view: one `TreeDataProvider` for the extension
(registered as the explorer view `lackey.task`; every folder's server feeds it, and the ended
view of an older task never replaces the task going, as in the Neovim buffer), drawn from the whole
`sorcerer/task` message. The pure part is `src/taskView.ts`: `parseTaskView` (the status bar's
`parseTask` plus the spend, steps, question, files and journal) and `taskTree`, which makes the
`TaskNode` rows (header, Steps, Question, Files, Journal) with their codicon names, folding and
ids; the ids are stable across redraws so VS Code keeps what the person folded. The words of a
state and the headings are the client's; the rest is the server's. No count cuts anything off: all
the steps and all the journal are rows, the Journal starts collapsed. The header's clock is
ticked by `TaskTreeView.tick` once a second while `state` is `running` or `asking`, firing only
the header node (VS Code finds a refreshed node by object identity, so `tick` edits the node it
gave out). `registerTaskView` makes the commands `lackey.task.show` (`ctrl+m l t`; opened cold it
asks `lackey.taskState`), `open`, `goToQuestion`, `diff`, `save`, `saveAll`, `journal` and `stop`;
diff, journal and stop run the server's `lackey.showDiff`, `lackey.journal` and `lackey.stop` with
the task's id (the file's path through `fileURLToPath`); save and save all call `saveListed` (the
`sorcerer/save` path) on the files whose `saved` is `unsaved`, so the server sees `didSave` as for
any save. The `lackey.taskRunning` and `lackey.taskUnsaved` context keys gate the title-bar
buttons; `contextValue` `lackeyFile.<saved|unsaved|lost>` gates a file row's. The Question row
runs the server's `lackey.goToQuestion` (`lackey.task.goToQuestion`), which shows the question's file with the cursor on
the answer line under it, as `ctrl+m l r` does. `src/taskMarks.ts` (over the pure `taskLines`
in `src/marks.ts`) draws the gutter sparkle on diagnostics of source `lackey`, code `task`.
`src/keys.ts` (`KEYS`, each with its chords, `actionsFor`: exact titles, or a prefix for the
offer and the labels) and `src/keyActions.ts` (`vscode.executeCodeActionProvider` at the
cursor; the labels in a QuickPick) make the commands of `ctrl+m a`, `ctrl+m q` and the
`ctrl+m l` group, `lackey.keys.*`, named apart from the server's `lackey.*` commands, which the
language client registers. `ctrl+m u` after a task is `src/undoLast.ts` (see [the
host](lsp.md#editor-keys)): the `workspace` middleware's `handleApplyEdit` remembers the task's
edits, and the undo runs *Undo this task* on the mark of code `task` nearest the last one. `binary.ts`,
`download.ts`, `offer.ts`, `working.ts` and `inline.ts` are byte-identical copies of scry's and
conjure's (CI `diff`s them; `Working` also shows a `$(sync~spin)` status bar item from the pure
`statusText` while anything is drawn, or a product's own sentence given to `say`; the tests
read only the text now, `statusShown`, since a history would grow with each clock tick; and leaves the grey text still, since cycling every
editor's decorations ten times a second costs more than it shows); with no binary it offers the release of its own version, as scry's
does, or says the installer line (`INSTALL_LINE`) once per version. Permission questions are the language client's own
`window/showMessageRequest` handler, a notification with buttons; a closed one answers `null`,
which the server reads as `Answer::Closed`, a deny.

## Tests

`tests/run_task.rs`: the use cases over a `ScriptedAgent` (`tests/support/scripted_agent.rs`)
that reports events and calls back through the **real** loopback port, as its helpers would, and
a `RecordingEditor` (buffers in memory, `person_edits` to type meanwhile, answers from a
queue). `tests/harness.rs`: `ClaudeAgent` against `lackey-fake-claude`
(`tests/support/fake_claude.rs`), which writes its arguments and first input line to files,
plays a script, really starts `lackey mcp` from `--mcp-config` and really runs `lackey
hook` from `--settings`, logging each result; after a `Read` step its hook input carries
`tool_input` and a `tool_response` shaped as claude's (`read_response`), so
`a_write_after_a_partial_read_is_refused_and_after_a_whole_read_lands` runs bug #16 through
the real hook; a step with `"subagent": true` adds `agent_id` and `agent_type`, as claude does
for a subagent's call (`a_subagents_whole_read_does_not_let_the_agent_write_the_file`). The `ScriptedAgent`'s `Step::Read` (`read_whole`) reads the disk the same way. It keeps its sessions as files
(`FAKE_LACKEY_SESSIONS`) the way slice 0 measured the real one: one id across `--resume`,
`total_cost_usd` the session's running total, `num_turns` per run, a session it never saw
refused with claude's message, and a medium `--allowedTools` does not name refused into
`permission_denials` (`the_fake_claude_keeps_one_session_id_across_resumes`). Like the real one it stops at a hook's
`continue: false` (`an_agent_whose_server_has_ended_stops_after_its_next_tool_call` points the
way back at a closed port). `tests/cli.rs`: `main_with` with a `Wiring` of
doubles (`lackey_answer_resumes_a_waiting_task_from_the_terminal`). The resume and the cap
across runs are in `tests/run_task.rs` (`ScriptedAgent::then` gives the script of each later
run). `tests/lsp.rs`: the server over `Connection::memory()` with a small editor
(`tests/support/lsp_editor.rs`: buffers, versions checked, every `workspace/applyEdit` applied
and reported, pickers answered from a queue), `StubJev` and `StubResearcher`
(`tests/support/model_doubles.rs`) and the vendored grammars: the design's walk (a claim
checked on save and offered, a task that writes, asks on a line, asks before a command, then
*Show diff* and *Undo this task*), keeping on save, a stub offered by rule, a question answered
and placed (written below with its origin line, a dated note opened beside, `-2` for a second
answer, both overrules and their labels, waiting on its mark without Jev, under the triage cap),
a task's note placed under its instruction or waiting there, then moved and dismissed, an
answer the editor refuses left waiting, a reply added in the unsaved buffer of the task's note,
labels and dismissal, an untrusted
project, ghost and note, and the task's view
(`served_handling` serves an editor that lists `sorcerer/task`; `served_paced` sets
`task_view_every`, so `task_messages_are_sent_at_most_four_times_a_second` uses an hour and
asserts exactly what was sent, with no wall clock deciding it; `close` closes a buffer unsaved;
`an_older_finished_tasks_view_keeps_its_done_message_and_journal` runs two tasks and saves the
first's file, so its view is sent while the second is the one the server heard last;
`two_files_changed` serves a finished two-file task for the *Keep this task* tests, which look at
the `sorcerer/save` the server sends, the message for an editor without it, the closed-unsaved
files, and that lackey saves nothing unasked). Two moments in it come later than they look,
and a test waits for what says they came, never a fixed pause: *do this* answers before its
task starts (`lackey.do` runs `do_region` on a thread), so `task_runs` polls `lackey.taskState`
until it says `running`; and an agent's question is written (the line under the instruction, or
the task's note and its `sorcerer/note`) before `ask_the_person` records it and
`Server::ask_question` keeps it, so until then no line offers *send this answer*, and
`question_asked` waits for the `lackey asks (…)` message said once it is kept. Waiting for the
text alone flaked on Windows CI, where the steps between (the record written to
`tasks.jsonl`, the task's view) run slower. `tests/place_reply.rs`: `place_reply` over a recording `ReplyPlaces`
and `StubJev::placing`. `tests/session_changes.rs`:
`GitSession` over a real git repository (a branch commit, an unsaved-in-git change, a new
file, and a `.env` that never shows). No test calls a model.

**The triage eval** (`tests/triage_eval.rs`, corpus `corpus/lackey/triage/`): 83 labelled
regions (43 asks: instructions such as `Fill this in` under an empty heading, `TODO: handle
errors`, `example here`, a bare `?`, `flesh out`; questions; claims; and 40 ordinary edits,
hard negatives among them: a note for later, documentation that states a behaviour, a
rhetorical question). Each case is `[find, replace]` edits on a scenario file
(`scenarios/<name>/files/`) with the scenario's `session.patch` as the session; the eval cuts
it with the vendored grammars, runs `triage_change` with Jev replayed from `jev/` (by
`question_key`) and checks `corpus.toml`'s `[passing_scores]` (`asks_offered_min`,
`false_offers_max`). `LACKEY_RECORD=jev` records the missing answers live and drops the
unused; `LACKEY_EVAL_VERBOSE=1` prints every case. `tools/measure.py` and `tools/score.py`
measured the context strategies against live Jev; the corpus's `README.md` says how.

**The placement eval** (`tests/placement_eval.rs`, corpus `corpus/lackey/placement/`): 23
labelled replies (answers, a task's reports, its quick and open questions; `inline` or
`buffer`) asked through `placement_question` and decided by `placement_of` at `INLINE_CUT`, and
6 final texts through `final_text_question` (`question`, `report`, `nothing`), Jev replayed
from `jev/`. A question with no recording scores nothing, so until the coordinator records the
corpus by hand (`LACKEY_RECORD=jev`, refused in CI) the passing scores are 0.

The VS Code extension (`editors/vscode/lackey/`): `npm run test:unit` covers the pure
files (`keys`, `marks`, `ghost`, `diff`, `taskView`, the copies, and `package.test.ts`: the manifest, the
chords, the version). `npm run test:e2e` (`test/e2e/run.ts`) makes a git
project with `cart.py`, its config naming `lackey-fake-claude` as the `claude` runner,
trusts it in a config directory of the run's own, and launches VS Code with the real `lackey
lsp`. The run drops `JEV_API_KEY`, `ANTHROPIC_API_KEY` and `OPENAI_API_KEY` from its own environment and passes `--force-disable-user-env`: without it VS Code on macOS and Linux takes the login shell's environment, and a key exported in a shell profile would reach the server. `test/e2e/lackey.test.ts` writes the fake's script (`FAKE_LACKEY_SCRIPT`) before
each case and answers the notifications with buttons from a queue: a stub typed unsaved is
offered by rule, `ctrl+m a` runs it, the first `write_file` is refused (unsaved and unseen) and
the second lands in the buffer, not on disk, with `⟳ lackey: writing…`; the status bar says
`· 0 of 2 ·` while the task runs (looked at as it runs, through the API's `status`); the ghost, the
note waiting on the instruction's line (no Jev in the run) and opened beside by *Move to a
note*, the agent's mark, the messages, a closed permission question denied and an
answered one allowed (from the fake's log, `FAKE_LACKEY_LOG`), the task's mark, *Show
diff* as a diff tab, *Show journal* and *Undo this task*; then a sleeping task stopped with
`ctrl+m q`; then a task whose steps and unsaved file are rows of the task view (read through the
API's `taskRows`), and `lackey.task.save` on the file's row writes the disk, marks the row saved
and the header `kept`; then a question: it waits on the instruction's line (no Jev), *Put inline* writes
it under the instruction, an answer typed under it gets the hint `ctrl+m a sends it`, typing
sends nothing, `ctrl+m a` on the answer sends it (the fake's log holds `the person answered:
…`, word for word), and the question and the answer leave the buffer when the task is done.
CI's `vscode` job runs it on ubuntu (under `xvfb-run`) and windows.
