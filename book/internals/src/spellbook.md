# Spellbook

`crates/spellbook/` is the package `sorcerer-spellbook`: the library `spellbook` and the program
`spellbook`. It comes from olifant (the maintainer's earlier, separate project), whose `olifant gen` wrote a convention's files from a
generator directory; spellbook keeps olifant's `generator.toml` keys and its error sentences,
and replaces olifant's tab stops with **holes**: placeholders that parse and say what belongs
there, so a person, an agent or conjure can fill them.

Spellbook depends on `sorcerer-core` and `sorcerer-lsp` only. It makes no model call.

## The modules

`domain/` (data and rules, no I/O):

- `config.rs`: `SpellbookConfig { enabled, exclude, sync_on_save }` (`sync_on_save` is read by the server's sync on save, `adapters/lsp/sync_on_save.rs`), `spellbook_config`, `PRODUCT`, `SPELLBOOK_IS_OFF`; `enabled` is read by `cli/run_cli.rs::run_command` and
  the server (`republish`, `wired_for_commands`).
- `generator.rs`: the types (`Generator`, `Input`/`InputKind`, `Query`/`QueryValue`,
  `Edit::{Create, Insert}`/`EditBody::{Template, Text, Copy}`/`OnExists`/`OnMissing`, `HoleSource`,
  `Use { generator, with, unless_exists, order: UseOrder }`;
  `InputKind::Enum { one_of, allow_new: NewValues }`; `InputKind::List { pattern, keys_of, parts }`,
  read by `list_kind`: `parts` the `[inputs.X.parts.Y]` hints as `ItemPartHints { help,
  suggest: Vec<Suggestion>, must_exist }` read by `part_read`, which also sets the part's `label`
  and `applies_when` on the pattern (`ItemPattern::with_part_label`, `with_part_applies_when`;
  `Keys::applies_when` reads one text or a list per part), and `with_flags` adds each
  `[inputs.X.flags.Y]` in the file's order (`section_order` of `inputs\.X\.flags`) as an
  `ItemFlag` (`ItemPattern::with_flag`), the built-in `optional` taking only `label`/`help`
  (`optional_flag_words`, `with_optional_words`); `Input { label, help, prompt, … }` with
  `label_text`/`help_text` (each falling back to `prompt`), `is_new(value, choices)` (no choice of the
  same snake form, `same_name`) and `default_uses`) and `read_generator(id, text, templates)`, which
  reads `generator.toml` key by key with errors naming the place (`[inputs.app] type: …`).
  `edit_body` takes exactly one of `template`, `text` or `copy` (`copied_file`: a path under
  `FILES_DIR`, kept as its path there; `copy` is create-only). `Generator.files` (the bytes of
  `files/`, which `read_generator` leaves empty and `generator_dir.rs` fills) and
  `Generator.notes_after` (`[notes] after`, read by `notes_after`) carry pack-shaped data;
  `Generator.holes` maps each `[holes.X]` to a `HoleSource`: `Derived { value }` or
  `Filled { guide: Option<Guide> }` (`hole` reads `guide = "mapping"` as the `Guide` at
  `guidance/mapping.md`); as does
  `Generator.tables` (the project's `tables.toml`, also left empty here and filled by the adapter)
  and `Generator.model` (its `model.toml`, read the same way, `None` without one). The
  workspace's `toml` sorts a table's keys, so the order of `[inputs.X]` headers and `[derive]`
  lines (which is the order inputs are asked and names derived) is read from the text with a
  regular expression (`section_order`, `derive_order`).
  Over a root's model: `InputKind::Picks { of, from, made, unless }` (`picks_kind`; `Input::is_picks`),
  `Input.asked_when: AskedWhen` (`asked(pairs)` gives `Asked::{Yes, No}`) and `Input.remember:
  Remember::{Yes, No}`; `Edit::Create.each` (create-only, so `refuse_keys_of_the_other` refuses
  it on an insert) and `when_input: WhenInput` on both edits (`Keys::when_input`; `holds(pairs)`,
  a name not among the values counting as empty), read through `Edit::each` and
  `Edit::when_input`. `Generator::root_input_of(input)` is the root input whose record keeps a
  remembered input: a picks input's `of`, else the last root input before it.
- `model_input_checks.rs`: `check_model_inputs`, called from `check_generator`:
  `picks_tick_a_list_of_an_earlier_root` (`of` a root input before it, `from` a list of
  `model_schema::ROOT` whose items have a `name`, `unless` a flag of those items),
  `made_is_the_path_each_writes`,
  `remembered_inputs_have_a_root`, `asked_when_tests_earlier_root_facts` (only `<root>_<fact>`
  of `ROOT_FACTS`, each `true` or `false`), `each_walks_picks_or_a_list` and
  `when_input_names_choices_or_facts` (a `Fixed` input's choices or `""`, or a root's fact).
- `picks.rs`: `PickOffer { input, items: Vec<OfferedItem { name, label, state, datum }> }` with
  `PickState::{New, LeftOut, Made}` (`word()`: `new`, `left out`, `made`); `default_value` (every
  new item) and `picked(value)` → `Picked { ticked, left_out }` (the ticked items' records in the
  model's order, the offered names left unticked), a name not offered being
  `InputStop::NotAChoice` with the offered names, a made one `made_already_text`; `name_of` and the label
  (`log_set(entry, reps, weight)`, from a `params` list when the item has one). `TickBoxes(Vec<TickBox
  { name, made: Made }>)::ticked(value, index, on)` is a `formEdit` tick: the ticked names after one
  box changes, in the boxes' order (`TickStop`, `tick_stop_text`).
- `list_rows.rs`: `ListRows`, a list's rows as `formEdit` edits them (each item's text as typed, a
  blank row `""`): `read`, `edited(pattern, &RowEdit)` (one row rewritten through
  `ItemPattern::item` and `item_text`, the others kept as typed; `RowStop`, `row_stop_text`),
  `written` (what `given` keeps), `filled` and `blank_rows` (what the form describes, and where the
  blank rows go back). See "The edits of `formEdit`".
- `hole_values.rs`: values inside a hole tag. `holes_filled(template, bindings)` (called first
  by `template.rs::render`) expands each hole tag's inside as a body (`item_named` makes a bare
  `item` read `item.name`) and keeps each filled name's written name (`HolesFilled::written_name`,
  what `[holes.X]` is looked up by); `holes_stood_in` gives the load checks the template with
  each value standing in as `x`, the insides to check as bodies, and the written names
  (`names_with_values`). Tags are found by `{=`/`=}` depth (`next_hole_tag`, `tag_end`).
  `generator_checks.rs::body_is_well_formed` refuses values in a hole name outside an `each`
  template and checks each inside with `check_body`; `holes_agree`, `cli/show.rs::hole_rows` and
  `plan_generation.rs::first_placeholder_hole` read the stood-in text. `holes_filled` refuses a
  filled name that is not letters, digits, `_` and `-` (`is_a_hole_name`); `render` refuses a
  filled instruction that is not plain, and the load check (`instruction_is_plain`) a written
  one, both by `is_plain_instruction` (`NOT_IN_AN_INSTRUCTION`: quotes, backslashes, braces, new
  lines, `$`, backticks, `*/`, `-->`); `fix.rs::finding_for_instruction` squashes a finding to
  match.
- `generator_problems.rs`: `GeneratorProblem { generator, file, why }` and the sentences:
  `unknown_key_text` (`content` → `text`, olifant's later keys → "arrives in milestone 2", else
  the nearest key by edit distance), `unknown_value_text`, `function_style_text`
  (`pascalCase(x)` → `{= x|pascal =}`).
- `generator_checks.rs`: `check_generator(generator, languages)`, the checks across the file:
  the language is the project's; an enum's `one_of` names a query whose glob uses only earlier
  inputs (an enum with `choices` is `InputKind::Fixed`: its list is its choices, `choices_for` returns it
  without resolving earlier inputs, and `one_of` and `choices` together are refused by `read_generator`); every edit's template exists in `templates/` and every `copy` in `files/` (`edit_templates_exist`); paths, derives, derived holes and notes use known names (the inputs, `TIMESTAMP`, the derived names: `known_names`) and no
  holes; every template body parses (core's `parse_body`) and passes `check_body` (above), and its text
  holds no `{{ name }}` around one of them (`refuse_braced_name`: other `{{ … }}` is an askama or
  Jinja page's own text); a hole
  has one kind and one plain instruction; a placeholder hole's kind is in the generator
  language's `[holes]`; an insert's phrases with no `{= =}` parse (`Anchor::parse`), its `unless`
  compiles once filled with stand-in values (`inserts_are_well_formed`).
- `fix.rs`: `Fix { generator, label, with, replace }`, `Replace { enclosing, text }`,
  `FixBuiltins` (the slots `files` bound, `dir`, `stem`, `file`, `finding`), `fix_inputs`,
  `fix_label`, `check_fix` (with `FixGenerator::{Absent, Broken, Takes}`: the load-time check of
  a fix against the project's generators), `finding_for_instruction` (one line, no quotes or
  backslashes, whole however long) and `with_instructions_filled` (the values inside a `replace`
  hole's instruction filled before rendering, since `pieces` cannot nest `{= =}`).
- `anchor.rs`: `Anchor::parse` (olifant's `<position> <target>` phrases: `Position`, `Target`),
  `Resolution::{At(Place), Missing, Several, Refused}`, `Place::{Lines, InLine}`,
  `resolve_in_text` (the targets that need no grammar: `marker`, `line matching`, `file`),
  `resolution_text` and `anchor_text` for the sentences.
- `change.rs`: `TextChange` (whole lines, rows from 0), `apply_changes` (bottom up, refusing
  overlaps), `change_at` (a rendered text placed at a `Place`, indented, in the file's line
  ending), `changes_between` and `hunks` (both over `similar`), `added_lines`, `kept_lines` (each
  line of the new text that was in the old, with where it was), `added_and_removed`,
  `with_line_ending`.
- `holes_table.rs`: `holes_table(language)` reads `[holes]` strictly from `Language.rest`;
  `placeholder(language, kind, name, instruction)` fills a kind's template with core's `fill`.
- `inputs.rs`: `Given` (what was typed; `with_timestamp(timestamp)` adds the built-in
  `TIMESTAMP` unless given, `has_timestamp` says whether it was; `with_project_folder(root)` adds
  the built-in `PROJECT`, `project_name_of(root)`: the root folder's words in snake form, empty when
  they do not start with a letter), `Values` (inputs, then the built-ins `project` and `timestamp`
  (`with_built_ins` over `built_ins_of`, not counted among the recorded inputs, each left out when
  the generator declares an input of that name), then derived names, in order, as `fill` takes
  them; `with_derived`; `default_of` fills an input's `default` over the built-ins and the inputs
  so far, an empty result counting as no default; `with_unasked` keeps an input `asked_when`
  left out as `""` and `asked(name)` says so; `with_picks`/`picked` keep a picks input's
  `Picked`, which `bindings` gives as the list of ticked records; `with_item` binds `ITEM` for one
  item of an `each`, its name in `pairs` and its record in `bindings`; `items_of` gives an
  `each` its items; `model(name)` a root input's model),
  `InputStop` and `input_stop_text` (`InputStop::NoChoices { input, query: EmptyQuery { glob,
  exclude, known } }` is an enum whose filled glob matched nothing, with its filled excludes and
  the inputs resolved before it: `port: nothing matches src/features/progress/ports/*.rs`;
  `InputStop::BadItem { input, item, why }` for a list item that
  does not follow its pattern), `is_a_name`, and
  `query_choices(files, glob, exclude, value)`: the glob compiled with `literal_separator` (so `*` is one
  folder), matched against every file **and every folder above it**, read as the parent
  folder's name, the stem or the path; a match that any `exclude` glob (a `[query.X]` `exclude`, filled like the glob in `choices_for`) also matches is dropped.
- `timestamp.rs`: `Timestamp` (`at(time)`, the clock's second; `parse` and `text`, the
  `YYYYMMDDHHMMSS` form; `next(last, now)`, the clock's second, or one past the last one issued
  when the clock has not moved past it).
- `writers_of.rs`: `generators_writing_to(query, generators)` → `Maker { generator, inputs }`, for
  the hint under a `NoChoices` stop: a generator whose `create` path, its `[derive]` names written
  out and the query's `known` inputs it takes filled in, could be a file the query finds (a path
  with nothing left to fill is matched with the glob and the excludes; one with placeholders is
  compared a folder at a time, `could_be_the_same_name`), with those known inputs to suggest.
- `template.rs`: `render(template, values, holes, placeholder_of)` → `Rendered { text, holes }`:
  the body read by core's `parse_body`, expanded by core's `expand` against `Values::bindings()`
  (every name as text, each list input as its items, each lookup table as a record), then each
  `Expanded::Hole` filled (`Writing::place_hole`); each hole's line is counted where its text
  lands, so a block placeholder keeps the indentation the template gave the hole. A hole whose
  `HoleSource::Filled` names a `Guide` gets the placeholder of `with_guide` (the instruction and
  ` (guide: <path>)`), and its `HoleAt.guide` carries the path into the plan and the record.
  `Values` keeps a list input's text among the flat pairs (`with_input`) and its items beside them
  (`with_list`), so one-line templates and `[[uses]] with` pass the list on as typed.
- `list_items.rs`: `ItemPattern { parts, flags }`. `ItemPattern::parse`
  (`{name}:{kind}:{target?}`: `ItemPart { name, required, label, applies_when }`, optional parts
  last, no part named `optional`; `flags` starts as the built-in `optional`, an `ItemFlag` whose
  `FlagSpelling` is `QuestionMark`), `with_flag` (a `FlagSpelling::Word` flag before `optional`;
  refuses a name clash with a part or flag, a word that is not a name or is another flag's),
  `format_line` (`Write each as name:kind[:target][:unique][?], separated by commas.`, from the
  parts and flags), `item_parts` (parts then flags, what a template may read), `item_texts` (the
  items as text, split as `read_items` splits them), `item` (one item read, unchecked) and
  `item_text` (an item written back: `title:text:unique?`), and
  `read_items(text, PartKeys { keys_of, tables })` → `ReadItems(Vec<ReadItem { item: ListItem {
  parts, flags }, problem }>)`. `read_item` splits an item (`split_item`: `?` off the end, then
  `trailing_flag_words`, never the first segment, then the parts) and finds its first problem in
  part order, then flag order (`part_problem`: empty where `ItemPart::needed` and the part's
  `AppliesWhen::holds_for` the item, filled where it does not apply, not a name, not one of
  `PartKeys::choices`; `flag_problem`). Every sentence is a `…_text` function at the bottom or a
  method beside its caller (`choose_text`, `part_does_not_apply_text`, `not_a_choice_text`, which
  names choices by `Choice::short_name`, the `label` column's words before `:`). `ReadItems::
  first_problem` is what the plan stops with and the form's input problem; `ListItem::datum` gives
  a template the parts as text and every flag as a flag. `choices_for.rs::list_read` calls it as
  each input resolves. `generator_checks.rs::flag_words_and_applies_when_fit_the_tables` refuses a
  flag word that is a row of a table a part takes, and an `applies_when` value that is not a row.
- `tables.rs`: `Tables` (table → row key → column → text), `read_tables` (every cell text, errors
  naming `tables.toml [table.row] column`), `Tables::datum` for the bindings. `TABLES_FILE`.
- `template_checks.rs`: `check_body(nodes, BodyNames)`, the load-time checks of a body's tree,
  called by `generator_checks.rs::body_is_well_formed` for each template file and insert `text`:
  each loop (core's `loops_in`) walks a list input under a name that is not an input
  (`loops_walk_lists`); no hole inside a loop (`holes_in_loops`); every path (core's
  `walk_paths`, with the loops in force) is an item's part or flag (`item_path`),
  `loop.first/last/index` (`loop_path`), a plain name (`plain_name_path`), or
  `table[item.part].column` where `keys_of` maps that part to the table and every row has the
  column (`table_path`, `key_is_checked_against`). `BodyNames.each` is the input an `each` edit
  that writes the template walks (`generator_checks.rs::each_writing`): `item` is then a record of
  that picks input's list (`each_item_record`) or an item of that list input (`each_list_input`,
  through `item_path`), and a loop over a picks input walks its items (`picks_list`).
  `generator_checks.rs::templates_with_item` lets an `each` edit's path and a picks input's
  `made` use `item` (`ITEM`); nothing else may.
- `holes.rs`: `Hole { name, kind, instruction, source: HoleOrigin, guide, places }` (`guide`, the
  path of the guide `[holes.X]` names, also on `OpenHole` in `record.rs`, so `spellbook holes`
  prints it under the row),
  `HolePlace { file, line, text }`, and `HoleBook`, which gathers one generation's holes file by
  file (one hole per name, every place).
- `plan.rs`: `Plan { id, generator, inputs, files, holes, fix, notes, issued_timestamp }`
  (`notes`: the generators' `[notes] after`, then region hints; `issued_timestamp`: the
  `timestamp` spellbook issued it, `None` when given or for a sync), `FixOrigin`, `PlannedFile`
  (`new_file`, `copied(path, bytes)` (UTF-8 bytes become text; others `binary: Some(BinaryBody)`,
  which serializes as its length, with empty `text`), `bytes()` (what `apply_plan` writes), `left`, `changed(path, before, after)`, which works out `changes`, `hunks`,
  `added`, `removed`; `before` is what the apply checks the disk against; `region` and `set_up` when an
  owned region rewrote it), `FileStatus::{New,
  Skipped, Changed, Unchanged}`, `PlanStop` (with `FindingGone`, `NoReplaceCase`, `Anchor`,
  `NothingToDo(Applied)`, `RegionBroken`, `RegionWouldLoseLine`, `RegionsDoNotLoad`, `RegionNotThere`, `Region`) and `plan_stop_text`, `relative_path` (lexical: no absolute path, no `..` out),
  `plan_id` (eight hex digits of `fnv64_hex` over the generator, the inputs and the time).
- `region.rs`: owned regions. `Region { name, file: PathPattern, exclude, query: RegionQuery { glob,
  exclude }, item, init_at, comment, severity }`, `REGIONS_FILE`, `RegionsProblem`, `DeclaredRegions`,
  `parse_regions(text)`; `RegionInstance` (`Region::instance_in(file)`, `query_glob`, `query_excludes`,
  `items`, `opening_marker`, `closing_marker`); and the text work, all on plain strings: `find_block`
  (`Block { open_row, close_row, indent }` or `BrokenMarkers { row, why }`), `splice`, `Markers`,
  `with_markers_at`, `outside_every_block`, `adopt`, `first_lost_line` (which lets an opening marker's wording change) (`LostLine`). See
  [A sync, end to end](#a-sync-end-to-end).
- `refusals.rs`: `Refusal { loops, when, say }` (a `[[refuse]]`), `Refusal::template` and
  `sentences_of`; see [One generation, end to end](#one-generation-end-to-end).
- `record.rs`: `GenerationRecord` (a line of `generations.jsonl`; a fix adds `fix: RecordedFix`
  and `changed: Vec<ChangedFile>`, whose `region` names the owned region that rewrote the file), `OpenHole` and `HolesFile`
  (`holes.json`, a core `Versioned` at version 1), `record_of`, `open_holes_of`. Each
  `RecordedFile` carries `units: Vec<RecordedUnit>` (`name`, core `Fingerprint`, and `tokens`, the
  unit's core token fingerprint; left out of the JSON when empty or none, and missing in a line
  written before each existed), the units the generation wrote whole, which scry skips while they
  are unchanged. `units_written(file, after, before, earlier)` decides them, `after` and `before`
  being `UnitsOfText` (the units of the text as planned and as it was, each with its token
  fingerprint) and `earlier` a `WrittenEarlier` (`of(records)`: every unit the records name, by
  path, name and either fingerprint). Every unit of a `New` file counts. A `Changed` file is a
  `GrownFile` (the planned lines and `kept_lines(before, text)`), and its
  `units_written_whole` counts a unit when either every line of it holding a letter or digit was
  added and the file holds more units of its name than before (`how_many_more_of_each_name`, so
  a second crud's `impl From<…> for AppError` blocks count beside the first's), or the plan added
  lines to it and every line it kept was inside one unit of that name before that `earlier`
  holds unchanged (`grew_a_generated_unit`). So a unit of yours an insert grew, a unit the plan
  did not touch, or a fix's replacement that kept the found code is not recorded; none for a
  skipped or unchanged file.
- `open_hole_places.rs`: `still_open(hole, text)`: a placeholder carrying `hole <name>:` is
  found by that text anywhere, nearest the recorded line first; a short one (`todo_field`) as a
  whole word on its line or within `NEARBY_LINES` (20), standing between the same signs it was written
  between (`OpenHole.edges`, set by `render`), so a `()` type hole is not mistaken for the `()` of
  `Result<(), E>`.
- `path_pattern.rs`: `PathPattern::parse` and `matches(path)` (the slots bound): a rule's `files` and
  `exclude`, compiled to an anchored `regex` (`*` one name, `**` any folders, `**.ext` = `**/*.ext`,
  `{slot}` a lazy `[^/]+?` capture).
- `rule.rs`: `Rule`, `RuleBody::{Match(MatchForm), Query(String)}`, `Severity` (a rule that names none is `Error`; `warn` and `hint` are written out), `parse_rules(text)`
  (strict keys; `fix` or `[[fixes]]` read into `Rule.fixes`, both together refused; `missing` says
  "arrives in milestone 2b"; both `match` and `query` is refused; every regex is compiled once to catch a bad one early). `rule_query.rs`: `query_text`, the
  short form written as tree-sitter query text (`@finding`, `#match?`, `#not-match?`, backslash and
  quote escaped).
- `finding.rs` (`Finding`, whose `node_text` is not serialized and whose `region: Option<RegionDrift>`
  is flattened into a region's finding; `REGION_STALE`, `REGION_NOT_SET_UP`, `REGION_BROKEN` beside
  `ALLOW_WITHOUT_REASON` and `UNKNOWN_RULE`; `RawFinding` with the node's `kind`
  and `Span` (rows and bytes) and the `unit` around it, which `QueryRules` fills from core's
  `units_of`/`unit_at`; `fingerprint`: seven hex digits of `fnv64_hex` over the rule and a text with
  whitespace collapsed; a rule's finding uses `RawFinding::fingerprint(text)` =
  `rule_finding_fingerprint(rule, unit, line)`, the unit's name and the finding's whole first line,
  so identical matches in different definitions or on different lines differ while edits elsewhere
  leave it alone; allow warnings and regions fingerprint their own words), `allow.rs` (`allow_comments`, `silencing`),
  `report.rs` (`ReportFile`, `with_files_replaced`, `sort_findings`; `report.json` is a core
  `Versioned` at version 1). `Finding.existing` is set by the baseline and left out of the JSON when
  false.
- `baseline.rs`: `Baseline` (sorted `BaselineEntry { file, rule, fingerprint }`), `parse_baseline`,
  `baseline_text` (the header and `[[baseline]]` tables), `Baseline::of(findings)` (rule findings
  only, never a region's), `Baseline::marked(findings)` (each entry marks one finding `existing`, by
  count, in the findings' order), `Baseline::marked_unchanged_first(findings, unchanged)` (the same,
  but the findings `unchanged` names take the entries first: `check --since` passes "not on an added
  line") and `Baseline::change_to(newer)` (`BaselineChange { paid_off, new }`).
- `pack.rs`: `PackAddress::parse` (`<repo>[@rev]`: the last `@` with no `/`, `\` or `:` after it),
  `PackRecord` and its `text()` (`.sorcerer/pack.toml`: `name`, `repo`, `rev`), `pack_name`
  (the pack's root `pack.toml` `name`, else the repository's folder), `PACK_RECORD`,
  `SPELLBOOK_DIR`, `PackStop` and `pack_stop_text`; `PackRecord::read` reads the record back for an
  update (`PackStop::NoRecord`, `PackStop::BadRecord`).
- `pack_merge.rs`: the update's per-file merge, no I/O. `merge_pack(recorded, now, here)` takes the
  pack's files at the recorded commit and now (`PackFiles`, path → bytes) and a reader of the
  project's copy, and returns a `MergedFile { path, merge }` for each file it writes, removes or
  leaves for the person; `merge_one` decides one file from its three versions (`FileMerge::Added`,
  `Updated`, `Removed`, `ChangedOnBothSides`, `RemovedHereChangedThere`, `ChangedHereGoneThere`;
  `None` when the pack did not change it or the project has the pack's version), comparing with
  line endings aside (`same_text`) and writing an `Updated` file back in the project's endings
  (`in_the_line_endings_of`). A file renamed by case alone (`case_renames`) is merged as a rename
  (`merge_rename`: `Removed` old and `Added` new, or the new merged against the old's recorded
  copy), so a disk that does not tell case apart never loses it. `pack.toml`, `state/`,
  `spellbook/records/` and `pack-new/` are left out by `is_the_projects_own`. `PACK_NEW_DIR` is
  `pack-new`; `pending_copies` decides what becomes of each copy an earlier update left there
  (`PendingCopy::Done` when the person took it or this update settles the file, `Replaced` by
  the pack's newer copy when untouched, `StillToMerge` (shown as `FileMerge::StillToMerge`), or
  `MergeUnderWay`, which stops the update).
- `rule_settings.rs`: `with_project_settings(rules, settings) -> ProjectRules { run, off }`: the
  `[spellbook.rules]` severities laid over the rules, `off` ones left out of `run` and listed, a
  setting for no rule refused naming it. `config.rs`'s `SpellbookConfig.rules` holds the settings
  (`RuleSetting::{Hint, Warn, Error, Off}`).

`ports/`: `generators.rs` (`Generators`: `all`, `named`), `grammars.rs` (`Grammars::for_path`:
the loaded language of a path, or none; `covers` and `comment_marks` (core's `CommentMarks`: a
comment's start and, where comments close, its end), which `CachedGrammars` answers from the
language's data without loading a grammar), `workspace.rs` (`Workspace::write_new(path, bytes)`,
`Workspace::still_holds(path, before)`, `Workspace::write_changed(path, before, after)`,
`WriteRefused` with `Changed`),
`generation_store.rs`, `holes_store.rs`, `clock.rs`, `issued_timestamps.rs` (`IssuedTimestamps`:
`last`, the last `timestamp` an applied plan was issued, `None` when nothing readable is kept;
`keep`), `rule_runner.rs` (`RuleRunner::findings_in`,
`RuleRunner::enclosing(file, text, span, kinds)`: the nearest node of those kinds around a
finding), `anchors.rs` (`Anchors::resolve(file, text, anchor)`, and
`resolve_inserting(file, text, anchor, inserting)`, which an insert's `at` uses so a target may
choose by the text; its default is `resolve`), `report_store.rs`, `pack_source.rs` (`PackSource::fetch`
→ `FetchedPack { rev, manifest, files: Vec<PackFile> }`, `PackSource::fetch_since(address,
recorded)` → `PackRevisions { recorded, now }`, and `SorcererDir` (`holds`, `read`, `write`,
`remove`, `files_in`, `no_link_at`):
the project's `.sorcerer/`; the `Workspace` port refuses a generator's writes there, but for an
aggregate's record).

`usecases/`: `list_generators.rs` (`GeneratorSummary`, also the editor's picker reply),
`describe_form.rs` (`describe_form`, `FormDescription`: the inputs of the form `spellbook.form`
replies with), `edit_form.rs` (`form_reply` and `edit_form`, `EditedForm { given, inputs,
plan_inputs }`: the reply of `spellbook.form` and `spellbook.formEdit`, over `describe_form`;
`FormBeforeTheEdit` works out an edited input's text, `EditRefused` says why it could not;
`FormPlace { project_root, here }` is where the form is drawn, the root giving the built-in
`project` as the plan reads it; `plan_inputs` picks what goes to the plan),
`pick_offer.rs` (`pick_offer`: a picks input's items from the model `before.model(of)` holds,
without those whose `unless` flag is set, each `made` when its `made` path, filled with
`Values::with_item`, exists, else `left out` when `remembered` says so, else `new`;
`remembered`: the root's record's `Choice` for an input with `remember`, read through
`Records`; `remembered_value`: a plain input's value from it), `choices_for.rs` (`resolve_inputs`, `choices_for`, over `&InputSources` (`InputSources::new(view, shapes)`: the files and the
shape reader a root input needs, and a `OnceLock` that keeps the aggregates once `aggregates_for` has read them, so one request reads them once; build one per request); `root_model`, `root_named`, `aggregates_for`, `root_choices`), `plan_generation.rs` (`PlanDeps`, which
carries `anchors`, `shapes`, `regions` and `timestamps` (`input_sources()` pairs its view with its shapes), and whose `timestamp_to_issue` is
`Timestamp::next(timestamps.last(), clock.now())`; `plan_generation` = `plan_edits` then `refresh_regions`; `plan_edits`'s `Insert` places an insert edit and its `with_used` plans each
`[[uses]]` over a `PlannedView`), `sync_regions.rs` (`SyncMode::{Refresh, Init, Own}`, `SyncPlan`
with `blocks`, `owned`, `left` and `keeps_nothing`, `plan_sync`,
`refresh_regions`, `region_findings`, `instances`, `not_set_up_text`; the private `Keeper` does the
work), `sync_owned.rs` (`plan_owned`, `plan_take_over`, `owned_findings`, `KeptOwned`, `OwnedLeft`
with `LeftBecause::{DoesNotBind, RecordStale, TakenBack}`; see [Owned files](#owned-files)),
`owned_writing.rs` (what a generation and a sync share to write an owned file: `owned_text`,
`comment_marks_of`, `owned_files_in`, `is_spellbooks`, `owned_mark`, `owned_files_planned`),
`planned_view.rs` (`PlannedView`: a `CodebaseView` that answers
`exists`, `text` and `glob` with the plan so far laid over the project and passes every other
question on; a folder `exists` when a planned file lies under it, by whole path segments), `fixes_for.rs`
(`FixOffer`, `fixes_for`, `built_in_fix_offer`), `plan_fix.rs` (`FixDeps`, `FindingAt`, `plan_fix`), `apply_plan.rs`
(`ApplyDeps`, which carries `grammars` to find units with and `timestamps` to keep the plan's
`issued_timestamp` in, `apply_plan(deps, plan, ChangesLanded)`, `AppliedGeneration` with `changed`;
`units_written_in` reads every earlier record into a `WrittenEarlier`, parses each kept new or
changed file's planned text and `before` with core's `units_of` and `TokenFingerprints::of_units`
and asks `units_written`, records none for a fix or a file whose grammar cannot be had), `open_holes.rs` (`HolesDeps`, `open_holes`), `check_files.rs` (`CheckDeps`, which carries `regions`, `off` and `baseline`, `check_files`), `check_project.rs`
(`check_project`), `check_since.rs` (`check_since(deps, rev)`), `check_texts.rs`
(`check_texts(deps, texts)`: texts not on disk, over a `PlannedView`), `install_pack.rs`
(`InstallDeps`, `install_pack(deps, address)` → `InstalledPack { record, copied, kept }`: refuse a
project with `.sorcerer/spellbook/` before fetching, fetch, copy what the project lacks, keep what
it has, write the record), `update_pack.rs` (`update_pack(deps, address)` → `PackUpdate::AlreadyAt`
or `PackUpdate::Updated(UpdatedPack { from, record, merged })`: read the record, `fetch_since`,
stop when the pack is at the recorded commit, `merge_pack`, `pending_fates` (stop on
`PackStop::MergeUnderWay`), `changes_of` (`Changes { removals, writes }`), `no_link_in_the_way`
(every path through `SorcererDir::no_link_at`, before anything is written: `PackStop::ProjectLink`),
`make` (removals first, so a folder the pack turned into a file is gone before the file is
written; a refusal part way is `PackStop::PartlyUpdated { why, done }`), write the record last
so a stopped update runs again; the CLI's `init::update` and `update_text` print it, then
`runs_code_now_text`: the settings core's `needs_trust` lists after the update and did not
before).

`adapters/`: `generator_dir.rs` (`GENERATORS_DIR`, `generators_in`, `generator_named`,
`guides_are_there` (each `Guide` a hole names is a file under the generator's `guidance/`; then
`Generator::with_guides_in` makes its path the project's),
`tables_beside` (`tables.toml` in the folder above `generators/`, none when absent), `model_beside`
(`model.toml` beside it, checked against the tables; a problem there is a `GeneratorProblem` with
`file: "model.toml"` only for a generator whose `Generator::reads_roots()` holds (a root input, a
part's `must_exist` or `suggest` over `roots`); any other loads with `model: None`), `project_tables` and `project_model_conventions` (the same two files for a
command that has no generator, such as `spellbook model`), `files_in` (a
folder's files as bytes: `files/` as is, `templates/` through `templates_in`, which refuses one that
is not UTF-8),
`load_generator`, which follows `[[uses]]` with `uses_agree`: each used generator there and
loading, its `with` names its inputs, no cycle, at most four in a chain; `GeneratorDirs`), `cached_grammars.rs` (`CachedGrammars` over
`Languages::for_path` and `Languages::load`), `disk_workspace.rs`, `git_pack_source.rs`
(`GitPackSource`: `git clone` (`--depth 1` with no revision) into a `tempfile` folder, `checkout
--detach --end-of-options REV` (a revision from `pack.toml` is never read as an option), `rev-parse HEAD`, then the `.sorcerer/` files read with `state/` left out and a link
refused; `GIT_TERMINAL_PROMPT=0` so it never waits; only `git` is run, the same on every platform;
`fetch_since` clones whole (`History::Whole`) and calls `read_at` twice, the address's revision
first, then the recorded commit, whose absence it says in `recorded_missing_text`),
`disk_sorcerer_dir.rs` (`DiskSorcererDir`; `remove` takes a file or a folder, and
`remove_emptied_folders` climbs up to `.sorcerer/` so a dropped generator leaves no empty folder
that would load as a generator without its `generator.toml`; `files_in` lists a folder's plain
files (`files_below`); `no_link_at` looks at `.sorcerer/` and each step to a path with
`symlink_metadata`), `jsonl_generation_store.rs`,
`json_holes.rs` (core's `Store` at `spellbook/holes.json`), `json_report.rs` (the same at
`spellbook/report.json`), `regions_toml.rs` (`load_regions`), `baseline_toml.rs` (`BASELINE_FILE`, `load_baseline`,
`write_baseline`), `rules_toml.rs` (`load_rules`, `RULES_FILE`; `check_fixes` checks every
rule's fixes against `generator_named`), `query_rules.rs` (`QueryRules`, the `RuleRunner` over
tree-sitter), `query_anchors.rs` (`QueryAnchors<G>`, the `Anchors` port over a language's query captures,
read through core's `Captures`), `query_shapes.rs` (`QueryShapes<G>`, the `Shapes` port the same way;
see "Reading a model"), `checking.rs` (`Wired::checking()`: the rules
read fresh with `[spellbook.rules]` over them, the baseline, the settings and the runner, then `Checking::deps()` and `Checking::fix_deps()`), `system_clock.rs`, `wiring.rs` (`Wired`, `live`, `wired`, and
`plan_deps`/`apply_deps`/`holes_deps`; `Wired.regions` is `regions.toml` read once),
`timestamp_file.rs` (`TimestampFile`, the `IssuedTimestamps` port as
`.sorcerer/state/spellbook/timestamp`, one line).

`adapters/lsp/`: the server, below.

`cli/`: `arguments.rs`, `model.rs` (`spellbook model`: `asked_for` tells a name from a file, `model` calls `find_aggregates` and prints `list_text` or `read_back_with_problems`; exits 1 on `FoundAggregates::name_stop_sentence` / `not_an_aggregate_text`, 2 without `model.toml`), `file_arguments.rs` (`relative_to_root`: `check`/`holes` file arguments made project-relative), `run_cli.rs` (`main`, `main_with(args, cwd, env, wire, out, err)`),
one file a cli subcommand (`init.rs`, `list.rs`, `show.rs`, `new.rs`, `fix.rs`, `sync.rs`, `holes.rs`, `check.rs`, `doctor.rs`, `trust.rs`, `lsp.rs`, `run_tests.rs`, `tests_for.rs`;
`run_before_a_project` serves `lsp` and `init`, which run before a project is opened: `init` takes
`Project::root_above(cwd)`, else the folder itself),
`format.rs` (`columns`, `count`, `input_hint_text`, the line under an input's stop: `give it with
--set X=VALUE`, or for `NoChoices` the generators named by `domain/writers_of.rs`
(`generators_writing_to`, above) as `make one first: spellbook new port --set feature=progress`
(`make_command_text`; a value a shell would misread is single-quoted), or `create one first`
when none, and the plan rows the commands share: `file_row`, which words a region's
row `(region NAME: +a −r)` or `(region NAME: set up, N items)`, `hunks_text`, `notes_text`), `console.rs`.

## One generation, end to end

1. `generator_named` loads the directory: `read_generator`, the `files/` bytes, `tables.toml`, then
   `check_generator` (with `keys_of_name_tables`, `tables_are_not_named_like_inputs` and each
   body's `check_body`).
2. `plan_edits` adds the built-in timestamp, `PlanDeps::timestamp_to_issue` (the clock's second,
   or one past the last one kept when the clock has not moved past it), and keeps it as the
   plan's `issued_timestamp` (`Given::with_timestamp`; `--set timestamp=…` wins and is not kept),
   and the built-in `project` from `PlanDeps::project_root` (`Given::with_project_folder`). `resolve_inputs` takes the inputs in the generator's order: a given value (an enum's
   checked against `choices_for`, an ident's against `is_a_name`), else (`untold`) the default
   filled by `Values::default_of` (a template over the built-ins and the inputs before it;
   `generator_checks.rs::defaults_name_earlier_inputs` refuses one naming a later input at load,
   and `Input::default_uses` lists the inputs it reads), else the only choice of an enum that
   takes no new name (`takes_new_names` is false: an `allow_new` enum never takes its one choice
   unasked), else empty when optional, else `InputStop::Missing { input, label, choices }`. The
   default comes before the only choice because the form (`describe_form`, over the same
   `resolve_one`) shows it, and the command line must take what the form shows. A remembered
   input's value in its root's record (`remembered_value`) stands in for its default.
   `resolve_up_to` first asks `Input::asked_when` over the values so far (`Asked::No` gives
   `Values::with_unasked`; a value given for it stops with `not_asked_text`), takes a picks input through `resolve_picks` (the value given, else
   `PickOffer::default_value`; `PickOffer::picked` keeps its items), and any other through
   `resolved_input`. A root input (`Input::is_root`: an enum whose
   `one_of` is `ROOTS`, spellbook's own query) takes its choices from `find_aggregates`
   (`found_by_query` → `found_roots`, the menu values of `FoundAggregates::choices`); a given value
   goes through `root_named` instead of the choice check, so a shared name stops with
   `InputStop::AmbiguousRoot { spellings, why }` and a root whose file is not an aggregate with
   `InputStop::RootNotRead` (`FoundAggregates::why_root_is_not_read`). `with_model_of_root` then
   keeps the aggregate's `datum()` in `Values::with_model`: `Values::bindings` binds the input's
   name to it (after the text, so it wins in a body), while `pairs` (what `fill` reads for a path,
   a default or a derived name) gives the root's own name from the model (`root_name_of`), never
   `catalog::Exercise`, and `given_pairs` (what `[[uses]] with` fills over) the value as given.
   `FoundAggregates::named` compares names by `same_name`, as other enums do. A value given empty (`given_empty`) is
empty for an optional input, over its default or its only choice, and `Missing` for a required
one. A list
   input's value is read into items (`list_read`: `ItemPattern::read_items`, each item with its
   problem), and each part with a `must_exist` (`MustExist { query, made_by, when }` on
   `ItemPartHints`) is checked by `targets_exist`: a filled part of an item with no problem yet
   and matching `when` must be among `query_values` (the same query reading as an enum's,
   `found_by_query`, read only when some item needs it), else that item gets the problem
   `"people" does not exist yet: make it first with crud.` (`does_not_exist_text`). The first
   item's problem stops the plan as `InputStop::BadItem { input, why }`. A tables input
   (`InputKind::Tables { of }`, `Input::lays_out_tables`) takes its value as given, empty when
   none (`resolve_one` checks nothing: the tables say what is wrong), and `with_tables_laid_out`
   then calls `propose_tables` (`usecases/propose_tables.rs`): the aggregate the `of` input names
   (`aggregate_of`, through the same per-request `aggregates_for` cache), the record
   (`record_of` over `InputSources::records`: a seed only when `RecordAge::Current`; stale or
   broken it is a `RecordSeen` the form shows, never a stop), `TableChanges::read` of the value
   `over` the record's changes, `OtherTables` from every other record whose aggregate is in the
   project now (`other_tables`: a record a moved feature left behind claims no names), then
   `Laying::proposed`, which calls `TableLayout::propose` and, when it stops on a change from
   the record that no row takes (`LayoutStop::change_with_no_row`, `ChangeOrigin::Record`),
   drops that change (`TableChanges::without`) and tries again, naming it in
   `ProposedTables::dropped` (the form's `record.dropped`, the CLI's record line). A stop is `InputStop::Layout { input, why, fix }` (`fix`, a `LayoutFix` from `LayoutStop::fix`: `TheProject` makes the CLI's `input_hint_text` offer no `--set` line), the sentence from
   `changes_stop_text` or `layout_stop_text(stop, generator id)`. `Values::with_layout` keeps the
   `ProposedTables { layout, changes, dropped }` (`domain/proposed_tables.rs`): `bindings` binds the input's
   name to `layout.datum()`, `pairs` keeps the changes text. `Values::with_model` also keeps each
   root's feature, file and facts (`root_pairs_of`), which `pairs` gives as `<input>_feature`,
   `<input>_file` and `<input>_shared`, `<input>_has_constructor`, `<input>_has_edit`
   (`ROOT_FACTS`, each `true` or `false`); the load checks know the names through `known_names`
   (`root_pair_names`). Load checks: `tables_inputs_lay_out_an_earlier_root`
   (in `generator_checks.rs`) and, for a body, `BodyNames::record_schema_of`, which checks a
   tables input's paths against `layout_schema::LAYOUT` as a root input's against
   `model_schema::ROOT`. Then
   `Values::with_built_ins` adds the timestamp, `with_tables` the lookup tables, and
   `Values::with_derived` adds `[derive]` in order. Then `refuse_what_it_does_not_write` (in
   `plan_generation.rs`) decides the generator's `[[refuse]]`s over those values: each
   `Refusal` (`domain/refusals.rs`, read by `generator.rs::refusals`) is one template,
   `Refusal::template` (its `for` loops around `{= if when =}say{= end =}`), rendered by `render`;
   `sentences_of` keeps each non-empty line once, and any line stops the plan as
   `PlanStop::Refused { generator, sentences }` (`refused_text`) before an edit is drafted. The
   load check `generator_checks.rs::refusals_are_well_formed` checks that template as a body
   (`body_is_well_formed`, so a part no value has is named) and refuses a hole in it. Which shapes
   are refused, and the words, are the pack's: the engine names none.
3. `plan_edits` (`own_edits`) takes the edits `edits_to_make` gives (in the file's order, an
   edit whose `WhenInput` does not hold over `Values::pairs` left out, an `each` edit once per
   `Values::items_of` its input, each an `EditToMake { number, edit, values }` whose values bind
   `item`), and for each: fill the path and keep it (`relative_path`, then
   `Fences::allows_relative`); an existing file is skipped or stops the plan; the body is a
   text, a `copy` (`PlannedFile::copied`: the bytes as they are), or a template rendered with `render`
   (bindings → `parse_body` → `expand` → holes placed) and the placeholders of **the language of the
   file's own path** (`Grammars::for_path`): a generator's `.html` or empty `__init__.py` is not
   the generator's language. A placeholder hole in a file no language covers stops the plan.
   Every new file a language covers is parsed (`parse_errors_of`), but a binary copy never is; an error line is
   `PlanStop::DoesNotParse` naming the template. Then the holes are gathered (`HoleBook`), the
   `[notes] after` filled, and `owned.toml` planned with an entry per owned file the own edits
   wrote (`owned_files_planned`, over the view the own edits read; an owned create is
   `draft_owned_file`, see [Owned files](#owned-files)), and the `[[uses]]` planned by `with_uses`
   in three steps: the uses with
   `first = true` (`UseOrder::BeforeOwnEdits`) from an empty `PlanSoFar`, then the own edits
   (`own_edits`) over `PlanSoFar::view_over` (the project as those uses leave it, so an insert finds
   a file a use creates), then the other uses. Each use goes through `with_used`, which skips it when
   its `unless_exists` path is on disk or under a planned file (`already_there`), hands the used
   generator this one's timestamp, merges its files (`PlanSoFar::with_files_of`: a file planned new
   and changed again stays new with the later text, and the holes planned already in it move with
   the lines the later plan put above them, `holes_moved_by`) and appends its notes once each
   (`PlanSoFar::with_notes`; the generator's own notes come first). Then, for a generator with a
   root input, `record_edits` (`usecases/record_step.rs`) plans each root's record from
   `ThisStep { generator, at, created }`: the record read now (one that does not read stops the plan with
   `PlanStop::RecordUnreadable`, so its other steps are never lost silently), the tables a
   tables input of that root approved with the shape now (`tables_approved_for`), else the
   record's tables with the shape they were approved for (`shape_and_tables`, so an earlier
   approval never seeds a changed model), this step's run beside the others, as a new file or a whole-file change marked
   `PlannedFile::record_of`, built on the record planned before it when there is one
   (`PlannedSoFar::record_at`: a `[[uses]]` over the same root, or an earlier root input of this
   generator on the same root, so each step keeps its entry and the plan has one file per record);
   `choices_remembered` gives the `[choices]` this step keeps for that root (each asked input with
   `remember` whose `root_input_of` is it: a picks input's `Picked::left_out`, another's value),
   and `choices_after` lays them over the record's earlier ones; `with_each_file` keeps each `each`
   file's path as `kept_path` gives it (`EachFile`), stopping the plan when two items of one edit
   write one path (`same_path_text`), and its holes are gathered by `HoleBook::with_file_alone`:
   scoped to that file (`HoleScope::OwnFile`), so no other file's hole of the same name joins
   them;
   a step's `files` are those it created over its runs (`files_created`), and `PlanSoFar::created`
   leaves the records out; `PlanSoFar::with_records` puts it in place of a record a `[[uses]]`
   planned. Then the id is made. Nothing is written. In an empty project this is the same: every shipped
   language is in `Project.languages`, so `check_generator`'s language check passes with no file
   of the language there.
4. `apply_plan` writes each new file's `PlannedFile::bytes()` through `Workspace::write_new` (`DiskWorkspace`
   refuses with `Fences::allows`, which follows links, and opens with `create_new`, so a file
   that appeared since the plan is never overwritten; `DiskWorkspace::may_write` also
   refuses anything in `.sorcerer/` but spellbook's own files, an aggregate's record or
   `owned.toml`, `is_in_sorcerer_dir`, `is_a_record_path` and `is_owned_files_path`; `kept_path` refuses a generator's output there at plan time), stops at the first refusal,
   then writes spellbook's own files (`PlannedFile::is_spellbooks_own`: the aggregate records and
   `owned.toml`) last and only when nothing was refused (`records_to_disk`,
   `write_records`; `first_changed_file_refused` checks them first, a new one with
   `Workspace::could_write_new`, so a refused record writes nothing and a record never names
   files that were not written), appends the
   record for what was written (with the units each file got whole, `units_written_in`, which
   skips the aggregate records), keeps the
   plan's `issued_timestamp` through `IssuedTimestamps::keep`, and adds the placeholder places to `holes.json`. Rows kept for
   a file it has just written whole are dropped first (`holes_after_generation`): that file replaces
   whatever was remembered at its path, so a file deleted by hand and generated again lists each
   hole once.
5. `open_holes` (through `looked_at_all`) re-reads each saved place and `still_open` finds it: a
   `hole <name>:` marker anywhere in the file, a short placeholder anywhere too when the row has a
   `frame` (it must stand between the recorded `edges`; on the recorded line that is enough, so editing
   or wrapping the rest of the line keeps the hole open, and on any other line it also needs the
   pieces of the line it was written in, `HolePlace::frame`, so another method's `()` does not make a filled
   hole open; a row with no frame is looked for only within `NEARBY_LINES`: a row from an old
   `holes.json`, and a placeholder alone on its line or on a line of holes only, whose line has
   no other pieces), nearest the recorded line first (`Search`; a recorded line past the end of a
   file that is now shorter starts from its last line, so the whole file is still tried).
   `lines_kept` then gives a line found by two rows of the same file, name and placeholder to the
   one recorded nearer to it (`outdoes`; as near, the one recorded further down), so neighbours
   with the same text do not pull each other onto one line and one placeholder is never two holes. `holes.json` is rewritten by
   `still_saved`: each open hole at its new line, a filled hole as it was (it is judged again on
   every look, so undoing a fill opens it again, wherever the text has drifted to) and a hole
   whose file is missing as it was (a stash or branch switch may bring the file back; it is not
   listed meanwhile). A generation's apply (`holes_after_generation`, over
   `HolesOfTheGeneration` from `apply_plan.rs::holes_of_the_generation`) first moves each saved
   row of a file it changed to where its line is now (`LinesMoved`, over `change::kept_lines`
   of the file before and after; a line the change replaced, or one past the end of the text
   before, stays). The moves are a diff's, not the inserts' own: the same text inserted directly
   above an identical block (one generation applied twice with the same inputs at `start of
   file`) is aligned the other way, the earlier row is dropped as the same place as the new
   one, and the lower placeholder goes unlisted. Below an identical block the diff is right.
   Fixing it means carrying each file's insert changes in the plan to the apply. Rows then leave only when the generation writes their file whole, or when the
   generation records a place with the same file, name, placeholder and line (`is_the_place_of`:
   the same place, as when a generation is applied, discarded and applied again). A generation
   that inserts a hole of a name already saved in that file keeps the earlier row: an insert
   leaves the earlier placeholder in the file, and the row moves with it when the insert lands
   above, so both stay open until each is filled. An earlier row that was filled loses the new
   placeholder's line to the new row, which is recorded on it (`lines_kept`).

## A fix, end to end

`cli/fix.rs::fix` parses `FILE:LINE`, reads the rules (`Wired::checking`) and calls
`usecases/plan_fix.rs::plan_fix(Checking::fix_deps(), FindingAt, given)`:

1. The file is read as it is now and the rules that look at it run again
   (`RuleRunner::findings_in`); the finding on the line is taken, or the plan stops with
   `FindingGone`. A gone finding whose fix's generator has nothing left to do
   (`plan_generation` says `NothingToDo`) is `NothingToDo(Applied::Fix)`: the fix was applied.
2. The fix is picked (`--fix`, from 1), its `with` filled from the finding (`FixBuiltins::of`,
   `fix_inputs`) and the person's `--set` laid over it.
3. `plan_generation` plans the generator. Its inserts are placed by `Insert::land_in`: the file as
   planned so far (or read now), `when` and `unless` checked, the body rendered with the file's
   language's placeholders, the first `at` phrase that resolves for that text through
   `Anchors::resolve_inserting`, the body placed by `change_at`, the holes counted on the file's lines, a new parse error refused.
4. `replacement` asks `RuleRunner::enclosing` for the first `replace` case's node kind around the
   finding; that node's whole lines become the rendered `text` (`finding` there is the replaced
   code; `with_instructions_filled` first), indented like the node.
5. `with_replacement` moves the replacement past the generator's changes above it in the same
   file (an overlap stops the plan) and rebuilds the file with `PlannedFile::changed`, so the
   file's `changes` are always against the text on disk.
6. The replaced file must still parse.

`apply_plan` then lands changed files first: `land_changed_files` checks every one with
`Workspace::still_holds` (`first_changed_file_refused`) before it writes the first through
`Workspace::write_changed`, so a file whose disk no longer has `before` refuses them all, nothing
written. Then it writes the new files, appends the record
and the holes. The server lands changed files itself as one `WorkspaceEdit` and calls
`apply_plan` with `ChangesLanded::ByTheEditor` ([A fix in the editor](#a-fix-in-the-editor)).

### Why an `Anchors` port

The use cases never parse. A phrase like `end of parameters in CloseTable.__init__` is resolved by
`adapters/query_anchors.rs` (`Parsed`, built once per file with `Captures::of`), and only through
captures, so the adapter names no language, node kind or grammar field:

| target | `Parsed` method | captures it reads |
|---|---|---|
| `imports` | `imports`, `top_level_imports`, `row_after_the_preamble`, `row_in_order` and `last_block` (given the text to insert, `end of` goes before the first import of the last block that sorts after it, when that block is in order by its collapsed text) | `@import.path` (`imports.scm`); a top-level statement that is a `@function.outer`/`@class.outer` holds its imports inside; the preamble is the leading `@comment.outer`s, `@docstring` (`docstrings.scm`) and `@preamble` (`preamble.scm`: a `package` or file-scoped `namespace` line) |
| `function NAME`, `class NAME` | `the_one`, `definitions`, `in_definition` | the definitions core reads as units (`definitions_of`: `@definition.<kind>` with `@name` from every query file, a definition on several nodes as one `NodeRun`; Rust's `definition.impl` from `impls.scm` holds `Type::method`), each a `Tagged` with its run and its `WholeDefinition`; `Class.method` asks for a definition whose run holds the method's. `before` is the whole's first row (above decorators, a signature, a doc comment), `after` the row after it; the body is `Captures::body_items` of the run |
| `parameters in F` | `parameters` | the function's own `@parameters` (`lists.scm`; not Rust's generics), items `@parameter.inner` |
| `call NAME [in F]` | `call`, `callee_text` | `Captures::calls` (`@reference.call` with `@name` from every file; Rust's `calls.scm` adds `Type::new(…)` and struct literals; matched by `@name` or by `callee_text`, the run's text before its list with comments and whitespace left out), the list from `Captures::arguments_of` |

Because the definitions are core's, a run two patterns capture under different names is one
definition, the first found: a language that tagged one node both a class and a function would
answer only to the first kind. No shipped language does (Rust's `definition.method` and
`definition.function` on one node are both a function here).

A list's separator is read from the list itself (the text between its last two items); a list of
one or none takes the language's `[syntax] list_separator` (`domain/language_syntax.rs`), and a
language without it refuses the place with a sentence. An empty list's place is after its first
child, the opening token. `Class.method` splits on the language's `unit_separator`. `row_after`
counts a node that holds its own line ending (Rust's `//!` comment) as ending on its line.

## A sync, end to end

An **owned region** is a list kept between two marker lines and rewritten whole from the files on
disk (the user chapter's *Owned regions and `spellbook sync`* has the keys). Everything below names no
language: the markers' comment syntax is the language's `comment` and `comment_end` (from
`language.toml`, read through `Grammars::comment_marks`; `opening_marker`/`closing_marker` write
`CommentMarks::around`, `find_block`'s `marker_of` reads `CommentMarks::inside`, so a closed
comment's markers are `<!-- spellbook:region … -->`; a language with no `comment` stops the plan
saying it cannot hold a region; a region's own `comment`, for a file no language covers, is a
line comment), the items are the person's `regions.toml`, the block is found by its text,
and the parse check and the `init_at` phrases go through the ports that exist.

1. **Load.** `Wired` reads `.sorcerer/spellbook/regions.toml` once when it is made
   (`adapters/regions_toml.rs::load_regions` → `domain/region.rs::parse_regions`) and keeps a
   `DeclaredRegions` (`Result<Vec<Region>, RegionsProblem>`): a command, or one server request, sees one
   reading. `PlanDeps.regions` borrows it; `Wired::checking()` turns a problem into the sentence `check`
   exits 2 with. `parse_regions` is strict (`unknown_key_text`), parses each `init_at` with
   `Anchor::parse`, dry-fills the query and item templates with core's `fill` over the names each may
   use, and keeps `file` inside the project and off `.sorcerer/` and `.git/` (`relative_path`).
2. **Instances.** `usecases/sync_regions.rs::instances(view, regions)`: every file of `view.glob("**")`
   (less `.sorcerer/`, `.git/`) that a region's `file` pattern matches and no `exclude` does
   (`Region::instance_in`, which binds the slots): a `RegionInstance { region, file, slots }`.
3. **The block.** `Keeper::state_of` finds the comment marker (`comment_for`: the language's, or the
   region's own `comment` for a file no language covers; both, or neither, is a `PlanStop::Region`),
   then `find_block(text, name, comment)`: the first non-blank text of each line, the comment marker,
   then `spellbook:region NAME` or `spellbook:end NAME`. No pair is `NotSetUp`; a broken pair is
   `Broken { row, why }`. `block_of` fills the query glob (`RegionInstance::query_glob`: the slots, the
   region file's `dir` and `file`), asks `view.glob`, and keeps the matches a literal-separator
   `globset` matcher accepts (core's `FilesView::glob` lets `*` cross folders; a region's `*` stays in
   one), less the query's excludes; `RegionInstance::items` renders each (`stem`, `parent`, `dir`, `path`,
   the slots), trims, drops empty lines, dedups and sorts by bytes. `splice` writes the opening marker
   (with the current glob), the items and the closing marker, each with the opening marker's
   indentation, in the file's line ending (`with_line_ending`); the same text back is `Fresh`, else
   `Stale`.
4. **Init.** Under `SyncMode::Init(name)` a `NotSetUp` instance of that region is set up
   (`Keeper::set_up`): the first `init_at` phrase the `Anchors` port resolves to whole lines
   (`Place::Lines`), moved past any block of the file's other regions it lands in
   (`outside_every_block` over `Keeper::blocks_in_file`), `with_markers_at` there, `adopt` (a line
   outside every block that is exactly an item is removed, so a hand-written list moves in instead of
   being declared twice; another region's items stay), then `splice`.
5. **The plan.** `Keeper::keep_all` goes file by file (two regions in one file are kept one after the
   other on the same text); a file whose text changed must keep every line but a block's items and the
   lines adopted (`refuse_a_lost_line` over `first_lost_line`: else `PlanStop::RegionWouldLoseLine`
   naming the line, which also catches a block nested in another), and is parsed again (`refuse_a_new_parse_error`:
   only a new error stops) and becomes `PlannedFile::changed(path, before, after)` with `region` (the
   names) and, for `--init`, `set_up` (the item count). Regions not set up are collected per region into
   `Plan.notes` (`not_set_up_text`); a broken pair is `PlanStop::RegionBroken`, which stops the whole
   plan. `plan_sync(deps, mode)` wraps this in a `Plan` whose generator is `"sync"` (inputs empty, or
   `init`), with `SyncPlan.blocks`, the number of blocks once applied (`regions up to date (5 regions)`).
6. **Apply.** `cli/sync.rs::sync` prints (`--check`: the stale and not-set-up lines and exit 1;
   `--plan`: `file_row` and `hunks_text` from `cli/format.rs`; nothing to do: `regions up to date`) or
   calls `apply_plan` unchanged: a region row is a changed file, landed through `write_changed` only
   onto the text the plan saw. The record's `changed[]` entries carry `region`.

### Every plan refreshes its regions

`plan_generation` is now two steps: `plan_edits` (the edits and the `[[uses]]`, as before; `with_used`
calls `plan_edits`, so a used generator does not refresh in the middle of the plan) and then
`refresh_regions(deps, plan)`. `refresh_regions` lays the plan's new and changed files over the
project with a `PlannedView` and runs `Keeper::keep_all` over it with no anchors (a plan never sets a
region up), so a file the plan creates is listed at once. `with_region_files` puts each rewritten file
into the plan: a new file keeps `New` with its text rewritten; a changed one is recomposed against
its disk text (`PlannedFile::changed(path, before, after)`, as `with_replacement` does), so its
`changes` stay one change from the disk; a skipped or unchanged file becomes changed (bistro's
`__init__.py`, which `command` skips, is `~ … (region commands-exports: +1 −0)`); any other is appended.
Not-set-up regions become notes; a `regions.toml` that does not load becomes the note `regions are not
being refreshed: …` and the plan goes on. `plan_fix` calls `plan_edits`, the replacement, the parse
check, then `refresh_regions` once at its end.

### Regions in `check`

`CheckDeps.regions` holds the loaded regions. `findings_of_files` adds `regions_out_of_step`, which
calls `region_findings(view, grammars, regions, Some(files))`: a `Stale` block is `region-stale` on its
opening marker's line (the region's `severity`) with `Finding.region = RegionDrift { region, added,
removed }` (flattened into the JSON); `NotSetUp` is `region-not-set-up` (warn, line 1); `Broken` is
`region-broken` (error). A region that cannot be kept (`PlanStop::Region`) is a config error naming
`regions.toml`, as a broken rules file is. `cli/check.rs::offers_for` gives a region's finding the
built-in `built_in_fix_offer` (`usecases/fixes_for.rs`; `domain/finding.rs::is_kept_by_sync` says which
findings take it): generator `"sync"`, inputs `region` and `file` (and `mode = init`);
`cli/fix.rs::region_finding_here` sends `spellbook fix` on such a line to `cli/sync.rs::sync`. `cli/doctor.rs::regions_row` uses the same `instances` and `region_findings` over
a `FilesView` and `CachedGrammars` whose `covers`/`comment_marks` read the languages' data, so the
doctor loads no grammar.

### Owned files

An **owned file** is written whole by a generator's `create` with `owned = true` and written again
by every sync (the user chapter's *Owned files* has the keys and the sentences). Nothing here names
a language: the owned line is written in the file's language's comment marks
(`Grammars::comment_marks`), and "the same file" is core's token comparison.

1. **The key.** `domain/generator.rs`: `Edit::Create { owner: FileOwner::{Person, Spellbook}, … }`,
   read from `owned` (a `CREATE_ONLY` key); `Keys::refuse_keys_beside_owned` refuses `on_exists`,
   `copy` and `each` beside it, and `domain/generator_checks.rs::owned_files_have_no_hole_to_fill`
   refuses a template with a hole the inputs do not fill (`first_hole_someone_fills`: any hole
   whose `[holes.X]` is not `source = "derived"`), and `owned_files_use_no_timestamp` an owned
   path or template naming the built-in `timestamp` (a sync issues none). `Edit::is_owned` asks.
2. **The list and the line.** `domain/owned_files.rs`: `OWNED_FILES`
   (`.sorcerer/spellbook/owned.toml`), `OwnedFiles` (by path; `read` strict, `with_entry`, `text`
   with the comment at its top), `OwnedEntry { path, generator, inputs }`, `header_line(generator,
   body, comment)` (`spellbook:owned by …`, from core's `generated_regions::OWNED_OPENS`),
   `with_header`, `has_owned_header` (the first line is a comment opening with `spellbook:owned
   by`), `is_owned_files_path`. It is read through the plan's view (`owned_writing.rs::owned_files_in`),
   so a plan sees what the plan so far writes, and the editor what its buffer holds.
3. **A generation.** `plan_generation.rs::draft_file` hands an owned create to `draft_owned_file`:
   `owned_text` (the comment marks, which a file must have: `PlanStop::OwnedNeedsComments`; the
   template rendered with `render_in_language`; the owned line on top; parsed, `DoesNotParse`), then
   new when the file is not there, `PlannedFile::changed` when it is spellbook's already
   (`is_spellbooks`: listed and its owned line on top), else `PlanStop::OwnedNotRegistered` naming
   `spellbook sync --own`. The file carries `PlannedFile.owned = OwnedMark { generator, made_from }`
   (`owned_mark`: the first root input's value, what to change instead), which `Draft::finished`
   keeps. `own_edits` then plans `owned.toml` with an entry per owned file (`owned_files_planned`:
   `Values::inputs()`, new or changed against the view's text, `None` when nothing changed).
4. **A sync.** `sync_regions.rs::plan_sync` runs `owned_files_of` before the regions:
   `sync_owned.rs::plan_owned` (or, under `SyncMode::Own`, `plan_take_over`), and the region
   `Keeper` then reads a `PlannedView` with the owned files' texts, so a region lists a file they
   write; `with_region_files` merges the two. `plan_owned` reads every entry (`kept_among`) and
   `state_of` each: `WrittenNow::bind` loads the generator and binds the entry's inputs, a tables
   input from the record (`bound_inputs`: `aggregate_of` the root, then `Records::read`; a current
   record's `changes().written()`, the approved tables, replace the entry's; a stale record is
   `LeftBecause::RecordStale`; no record keeps the entry's), then `resolve_inputs`; `text_at` finds
   the owned create whose `kept_path` is the entry's path and renders it with `owned_text`; anything
   that fails is `LeftBecause::DoesNotBind` with the stop's sentence; so is a `[[refuse]]` that
   holds for the bound values (`WrittenNow::bind` runs `refuse_what_it_does_not_write` after
   `resolve_inputs`). `compared` then plans a
   missing file new, leaves a file without its owned line (`TakenBack`), and compares by tokens
   (`sorcerer_core::domain::token_fingerprint::same_tokens`, the file's grammar, or the text when
   it has none): the same tokens are `Fresh`, anything else the whole file changed, written in
   the file's own line endings (`domain/change.rs::with_line_ending`, also in `draft_owned_file`
   and `taken_over`). The left
   files' sentences (`OwnedLeft::text`) are the plan's notes and `SyncPlan.left`.
5. **Taking over.** `plan_take_over(deps, generator, given)` binds the given inputs as a sync does,
   plans every owned create of the generator whole in place of what is there (`taken_over`), and
   `owned.toml` with their entries; `cli/sync.rs` builds `SyncMode::Own` from `--own` and `--set`
   (`SyncRequest::of`), and the plan's inputs carry `own`.
6. **Apply.** Unchanged: an owned file is a new or changed file; `owned.toml` is written with the
   records (`PlannedFile::is_spellbooks_own`), last, and only when nothing was refused, through
   `DiskWorkspace::may_write`, which lets it past the fence on `.sorcerer/`.
7. **Check.** `CheckDeps.owned` carries a `PlanDeps` (`Checking::deps` sets it; `None` checks no
   owned file); `check_files.rs::owned_out_of_step` runs `owned_findings` over the check's own view:
   `owned-stale` (error, line 1), `owned-waits` and `owned-broken` (warnings), only for the entries
   among the files checked. `owned-stale` offers `built_in_fix_offer`'s *Write it again* (`sync`
   with `file`), and `cli/fix.rs::owned_file_stale_here` sends `spellbook fix FILE:1` to the sync.
   `cli/doctor.rs::owned_files_row` reads the list alone.
8. **Writers.** core's `generated_regions_line` gives conjure and the lackey `OWNED_FILE_LINE` when
   a file they may edit starts with the owned line.

## The server

`spellbook lsp` (`cli/lsp.rs`, which runs before the project is opened: the editor sends its
root at initialize) serves `adapters/lsp/` through the host's `Product` trait
(`sorcerer-lsp/src/serve.rs`), the way conjure's does and without conjure's writer.

- `spellbook_server.rs`: `serve` and the product (`SpellbookServer`); `tracks_text` is true (full
  sync), so the host keeps each open document's text and version (`Client::text_of`) for the
  regions' sync, but the product does nothing on a change: the marks come from the disk, so a
  placeholder replaced and **saved** loses its mark, not on each keystroke. `opened` calls `Server::republish`, `saved` calls `Server::saved` (which
  forgets the file's landing text first, syncs the regions, then republishes the file and every
  other open region file; see "Regions in the editor" below); `closed` publishes an empty list for a file it
  published for. One exception to "from the disk": a file a fix is landing in, or has landed
  in and the person has not saved, is marked over the plan's text (`Server::landing`, filled by
  `remember_landing` in `landing.rs` before the `workspace/applyEdit`, read by
  `diagnostics_now`). Applying a fix makes the editor open a changed file it had not opened, and
  that `opened` would otherwise publish the old disk text's marks over the planned ones. Saving
  or closing the file forgets it; a refused edit forgets it and republishes the open files from
  the disk (`forget_refused_landing`).
- `server_config.rs`: `ServerConfig { open, cache, trust, clock }` (`live(env)`; tests give the
  vendored grammars and a clock they move; there is no `wire`, spellbook has no writer).
  `server_state.rs`: `Server` (`publish`, `republish`, `closed`, `trusted`) and `NOT_TRUSTED`.
- `commands.rs`: the sixteen commands (`spellbook.steps`, `spellbook.check`, `spellbook.status` and `spellbook.next` in `steps.rs`; the four test commands in `test_runs.rs`, see "Tests" below), all through `workspace/executeCommand`, which the product
  takes through `Product::request_later` so an apply can answer once the editor has landed its
  changes (`Server::execute(params, reply)`). Each opens the project
  afresh (config edits need no restart), refuses an untrusted one with a `{ "stop": … }` reply,
  and builds `Wired` (`wiring::wired`):

  | command | arguments | reply |
  |---|---|---|
  | `spellbook.generators` | none | `[GeneratorSummary]` (with `in_sequence`, a sentence or null, from `sequence_places::in_sequence_text`), each input with its `name`, `type`, `prompt`, `label`, `optional`, `allow_new: true` for an enum that takes new names (left out otherwise; the prompt chain offers `new…`) and, when the generator gives one, `default` (the editors put it in the input box: `vim.ui.input`'s `default`, VS Code's `value` by `textBoxOptions`); a broken generator is left out and logged |
  | `spellbook.choices` | generator, inputs so far, input | `{ choices }` or `{ stop }` |
  | `spellbook.form` | generator, inputs given or edited (a plain name→text map, as `spellbook.open` gives them), `here` (the current file relative to the root, or null) | `{ inputs, given, plan_inputs }` (`form_reply` in `usecases/edit_form.rs`): `inputs` is `FormDescription`'s (`usecases/describe_form.rs`), below, `given` is built from the inputs sent (`FormGiven::from_given`); `{ stop }` only for a generator that does not load |
  | `spellbook.formEdit` | generator, `given` (what the last reply carried), `here`, `edit` (one of the shapes in "The edits of `formEdit`" below; `FormEdit::read` in `domain/form_edit.rs`) | `{ given, inputs, plan_inputs }` (`edit_form`: the edited input's text worked out, added to `given` with `FormGiven::with_value`, then `form_reply`); `{ stop }` for a `given` of another version (`another_version_text`: open the generator again) or an edit that cannot be made (`EditRefused::Stop`: a row or box past the end, a made box, text a row or a change cannot hold, a tables edit after which the tables no longer lay out); a malformed-command error for a `given` that is not one, an edit of another shape, or one that does not fit its input (`EditRefused::Malformed`) |
  | `spellbook.plan` | generator, inputs, and for a fix `{ file, line, rule, index, version }`; the generator `sync` is the regions' refresh (inputs `mode = init` and `region` set one up; a fix argument is ignored) | the `Plan` as JSON (`id`, `files[{path,status,text,lines,region?,set_up?}]`, `notes`, `holes[{name,kind,instruction,source,places[{file,line,text,edges}]}]`; a changed file has `status: "changed"`, `hunks[{header,from,to,lines}]`, `added`, `removed`, `changes`; a fix's plan has `fix{rule,file,line,fingerprint,index,label}`), or `{ stop }` (a missing input adds `input` and `choices`; a finding gone and a fix already applied are stops) |
  | `spellbook.model` | a root's name (`Workout`, `workouts::Workout`) or a file's path (any text with a `/` or `.`), then `show` (true or false) | `{ aggregate, lines, problems }` (`Aggregate::json()`, `read_back_text`, `problem_lines`), `{ not_aggregate, path }` for a file that is not one, or `{ stop }` (no `model.toml`, a broken one, an unknown or shared name: `name_stop_sentence`, which names the file of a root that is not read) |
  | `spellbook.open` | generator, inputs (`{ root: "Workout" }`), `show` | `{ message }`: `run spellbook new persistence --set root=Workout` (`open_step_text`), also shown with `show`. It is what a step's code action runs; sorcerer.nvim registers its own handler (its window on the generator with those inputs given). VS Code's generator window opens from `spellbook.new` and the status view's Enter (`generateIn`, below); the extension does not take this command yet, so VS Code's lightbulb step reaches the server |
  | `spellbook.next` | root (as a root input takes it: `Workout`, or `catalog::Exercise` when two features share a name), and optionally `"status"` | what the editor's own handler would do, for an editor with none (`Server::next` in `steps.rs`): it asks the status for the root, then does `next.do` through `to_do_next` and `entered`. A form is `open_step` (`{ message }`: the command line, shown); a file or a hole is shown with `window/showDocument` (`shown_file`, `{}`); a check goes to `Server::check`, which keeps the trust gate and the one-check-per-root rule of `spellbook.check`; a sentence is said and answered `{ message }`; the status (always for `"status"`) is said as `status_text` and answered `{ status }`. A root that does not read, has no next step, or is checking already is `{ stop }` (`nothing to do next on Workout`), also said with `window/showMessage` (`Server::stopped`) since an editor with no handler ignores a command's reply. A hole's `column` is in characters; `shown_file` converts it to UTF-16 units (`editor_column`, from the line as edited) for the LSP position The editors register their own handler first, which asks `spellbook.status` again and does `next.do`, as `spellbook.open` does |
  | `spellbook.apply` | plan id, then optionally `{ "open_first_hole": false }` (`FirstHole::asked`; the status buffer applies so, and `Server::applied` then sends no `window/showDocument`; `land_generation`, `land_in_the_editor` and `generation_landed` carry the `FirstHole` through) | `{ changed, saved_to_disk, written, skipped, refused: null or {path, why}, holes, first: null or {file, line}, stops: [{ file, generation, name, kind, instruction, range }] }` (the holes this plan wrote only), or `{ stop }` for a plan that is gone or a changed file that moved on (`close_table.py changed since the plan; nothing was applied: fix again`) |
  | `spellbook.status` | root (a name, or null) and file (absolute or from the root, or null; `from_the_project_root` makes it relative through `project_relative`) | the `RootStatus` (`domain/step_status.rs`) from `usecases/root_status.rs` over the editor's buffers and records (`view_as_edited`, `records_as_edited`): `{ root, feature, label, headline, done, trusted, problem, flows: [{ id, name, input, steps: [{ number, name, key, generator, status, mark, line, notes, holes: [{ name, kind, file, line, column, end_column, text }], check, enter }] }], roots: [{ name, feature, label, mark, progress, shown }], start? }`; `enter` is one of `{ form: { generator, given } }`, `{ file: { path, line } }`, `{ say }`; `RootStatus` also has `next`, `{ text, do }` or null (see "The next step" under Sequences), where `do` is an `Enter` that may also be `{ hole: { path, line, column } }`, `{ check: { sequence, root, step } }` or `{ status: { root } }`; `{ stop }` for an unknown root. Sequences are no longer rows of `spellbook.generators` (`list_sequences` is only `spellbook steps`'s list) |
  | `spellbook.steps` | sequence id, and the root (`Workout`, or `feature::Name` when two features share it) or nothing for the first root | the `Checklist` (`domain/step_status.rs`) over the editor's buffers: `{ sequence, name, input, roots: [{name, feature}], root, trusted, steps: [{ number, name, generator, status, mark, line, notes, check: null or { state, at?, command } }], output_tail: null, problem: null }`; `roots` in the order `model.toml` finds them, `root` the one answered for; `trusted` is whether the project is on the trust list with its check commands as they are now (`Server::checks_trusted`, `sequence_dir::checks_trusted`); `{ stop }` for an unknown sequence or root |
  | `spellbook.check` | sequence id, root, step number (from 1) | `{ stop: NOT_TRUSTED }` at once when the project is not on the trust list (with these check commands), and nothing runs; `{ stop: "a check for Workout is running already: wait for it to end" }` while `Server::checking` holds the root; otherwise `Server::check` answers from a thread of its own (`std::thread::spawn`, the `Reply` moved in) once `run_check` is done, its runner listing the process in `Server::checks` so `shutdown` stops it: the checklist again, with `output_tail` the check's last lines (a list, at most 40) when it failed, or `problem` the `CheckStop` sentence (`check waits: …`, `the step Peek names no check`) when it did not run |

  `spellbook.form`'s reply is `{ inputs: [FormInput] }`, one per input in the generator's order,
  never stopping at a problem. Each `FormInput` has `name`; `label` (`Input::label_text`) and
  `help` (`help_text`); `control` and the fields that go with it (`Control`, a serde enum tagged
  `control` and flattened into the input); `value` (the given value checked as the plan would,
  else what the plan would take: the filled default, the only choice, or for a query enum with no
  default the choice whose match holds `here`, `query_choice_holding_here`; else the text given,
  else `""`); `default_uses` (`Input::default_uses`); `optional`; and `problem`, the `InputStop`
  sentence the plan would stop with for this input (`input_stop_text`, so the form and the plan
  say the same), or null; an empty required input is `Feature is missing` (its label). By control:
  Every `choices` in the reply is a list of `Choice { value, label? }` objects (`label` left out
  when there is none). `"text"` (an ident or a text) has nothing more; `"menu"` (an enum) has
  `choices` (the query's values now, or the fixed list, no labels), `allow_new` and `new`
  (`Input::is_new` of the value); a root input's menu has the choices labelled
  (`labelled_root_choices`: `workouts · Workout`), `allow_new` false, and the input carries `read:
  { lines, problems }` (`ModelRead`: `read_back_text`, `problem_lines` of the chosen aggregate) or
  `not_read: "<why>"` (`FormContext::model_read`), both left out for other inputs and for a root
  input with no value; with no value given, `query_choice_holding_here` takes the aggregate whose
  file is `here` (`FoundAggregates::choice_in_file`); `"rows"` (a list, `rows_of`) has `parts` (each `FormPart { name,
  label (the pattern part's), help, control: "menu" with choices (`PartKeys::offered`: the
  `keys_of` table's keys, each with its row's `label` column, less the part's `except`, which
  `ItemPart.except` holds since reading an item refuses those keys too) or "text" with suggest (words, and a
  `query:<name>`'s values now, each once, as `Choice` objects with no label, so an editor picks
  from them the way it picks from a menu), required (`ItemPart::needed`), applies_when? }`),
  `flags` (each `FormFlag { name, word?, label, help, applies_when? }`, the declared flags then
  `optional`, which has no `word`: it is written `?`), `format` (`ItemPattern::format_line`, for typists; the window does not show it)
  and `items` (every item of the value, `FormItem { parts: { part: text }, flags: { flag: bool },
  problem }`; the input's `problem` is the first item's, or the input's own such as `Fields is
  missing`). `applies_when` is `{ part: [values] }`, left out when the part or flag is for every
  item. A list's `must_exist` problem (`targets_exist`) lands on its item the same way. Example (a
  half typed row): `{ "name": "fields", "label": "Fields", "help": "The fields each model has,
  one per row.", "control": "rows", "parts": [ … ], "flags": [{ "name": "unique", "word": "unique",
  "label": "Unique", "help": "…", "applies_when": { "kind": ["text", "int"] } }, { "name": "optional",
  "label": "Optional", "help": "…" }], "format": "Write each as name:kind[:target][:unique][?],
  separated by commas.", "items": [{ "parts": { "name": "owner", "kind": "ref", "target": "" },
  "flags": { "unique": false, "optional": false }, "problem": "Choose what \"owner\" points
  to." }], "value": "owner:ref", "default_uses": [], "optional": false, "problem": "Choose what
  \"owner\" points to." }`. The editor sends as given only the inputs the person edited, so a
  default keeps following the inputs it reads until it is typed over (with `formEdit` that is
  the server's `given`, below); `describe_form` walks the
  inputs with a fold, each `FormContext::described` over the values before it (`resolve_one`,
  `enum_choices`, `list_read`, `control_of`); an input `asked_when` leaves out is skipped and
  kept as `Values::with_unasked`, and a root input's model is kept for the inputs after it
  (`Described::model`, from `root_model_of`). A picks input is `Control::Picks { items:
  Vec<FormPick { name, label, state }> }` (`picks_offered`, `form_picks`); `FormInput.note` is
  `FROM_THE_RECORD` when a remembered input took its root's record's value (`note_on`). `cli/show.rs::show_form` (`spellbook show
  <generator> --form`) prints the same description as columns (`form_text`, `form_row`), with a
  `format:` section of each list's format line (`format_row`). `cli/new.rs::list_format_text`
  prints the same line after a stop on a list input, so the command line still teaches the comma
  syntax the form never shows.

  **`given` and `plan_inputs`.** The server keeps nothing between requests: what the person has
  edited travels in the reply as `given` (`domain/form_given.rs`, `FormGiven`), and the editor
  sends it back with the next edit without reading it. On the wire it is `{ "version": 1,
  "values": { "model": "task", "plural": "" } }`: each input edited, as text (a list's comma
  text, a tables input's `address=value` pairs), `""` for one emptied; an input not there was
  never edited, so its default still follows. `FormGiven::read` takes an empty object as the
  form before any edit (and an empty list, which is how an empty Lua table arrives, for the
  whole `given` or its `values`) and refuses any `version` but `FORM_GIVEN_VERSION` (1) with
  `FormGivenStop::AnotherVersion`, which the server answers `{ "stop": "This form was drawn by
  another spellbook: open the generator again." }`, so a later spellbook can change the shape
  and an editor holding an old one is told to start over rather than misread. `plan_inputs`
  (`plan_inputs` in `edit_form.rs`) is what to send to `spellbook.plan` as the form stands,
  walked in the form's order: every input the person edited (`FormGiven::is_edited`; one
  emptied goes as `""`, so the plan does not fill its default again), and every other input
  with a value whose default reads only inputs sent before it (`is_the_plans_value`, over
  `FormInput.default_uses`; `input_read_as` maps a root's own names such as `root_feature`
  back to `root`). Everything else is left to the plan. The rule exists because the form
  works defaults out over the same inputs as the plan but not always over the same values:
  the form has no `timestamp` (the plan issues it), so a default over it cannot be filled and
  is empty, and a default that reads *that* input is filled over the empty text. Sending only
  what reads sent inputs leaves the whole chain to the plan. A choice preselected from `here`
  has no default and is sent, since `spellbook.plan` has no `here`. Examples: on `shape`,
  `model` typed `task` then `plural` emptied gives `given` `{ "version": 1, "values": {
  "model": "task", "plural": "" } }` and `plan_inputs` `{ "model": "task", "plural": "",
  "style": "plain" }` (`feature`, empty and not edited, is left out). With `stamp` defaulting
  to `m{= timestamp =}`, `file` to `{= stamp =}_init` and `path` to `src/bistro/{= file =}.py`,
  the form shows `stamp` empty and `file` as `_init`, and `plan_inputs` is `{}`; the plan makes
  them `m20261122120000` and `m20261122120000_init`. Once `stamp` is typed `m1`, all three are
  sent (`m1`, `m1_init`, `src/bistro/m1_init.py`). `spellbook.form`'s `inputs` keep only the
  names the generator declares (`FormGiven::from_given(given, generator)`, `Generator::has_input`),
  and so does the `given` a `formEdit` sends back (`FormGiven::declared_by`, in `commands.rs`
  `form_edit`), so a built-in sent in either does not travel in `given` and a `timestamp` a
  client slipped in is not frozen into `plan_inputs`; a `formEdit` of an input the generator
  lacks is a malformed command (`EditRefused::Malformed`, `unknown_input_text`: `the generator
  shape has no input modle`).

  **The edits of `formEdit`.** Every edit names its `input`; rows and tick boxes are counted from
  0 in the order of the reply's `items`. `FormEdit::read` reads the wire shapes with serde, each
  with exactly its own fields, into `FormEdit::{Text, Row { edit: RowEdit }, Pick, Table { edit:
  TableEdit }}`. `edit_form` works out the edited input's new text (`FormBeforeTheEdit::text_after`)
  and adds it to `given`; the server never keeps the rows, the ticks or the tables, only that
  text.

  | edit | example | the new text |
  |---|---|---|
  | text | `{ "input": "model", "text": "task" }` | the text |
  | part | `{ "input": "fields", "row": 1, "part": "kind", "text": "int" }` | `title:text,owner:ref` → `title:text,owner:int` |
  | flag | `{ "input": "fields", "row": 0, "flag": "unique", "on": true }` | `title:text` → `title:text:unique`; `optional` writes `?` |
  | add a row | `{ "input": "fields", "add_row": true }` | `title:text` → `title:text,` (a blank row) |
  | remove a row | `{ "input": "fields", "remove_row": 0 }` | `title:text,due:int` → `due:int` |
  | tick | `{ "input": "methods", "pick": 0, "on": true }` | `log_set` → `add_entry,log_set` |
  | rename | `{ "input": "tables", "rename": { "address": "Workout.entries", "name": "logs" } }` | `` → `Workout.entries=logs` |
  | put back | `{ "input": "tables", "put_back": "Workout.entries" }` | `Workout.entries=logs` → `` |
  | judge | `{ "input": "tables", "judge": { "address": "Workout.entries.sets.weight", "value": "table" } }` | `` → `Workout.entries.sets.weight=table`; `inline` over `…weight=table,…weight#table=set_weights` → `…weight=inline` |

  A row edit (`FormBeforeTheEdit::rows_after`) starts from the list's text as given, else the
  form's `value`, split into rows by `domain/list_rows.rs` (`ListRows::read`, over
  `ItemPattern::item_texts`, which splits as `read_items` does). It rewrites only its own row:
  `ItemPattern::item` reads it unchecked, one part or flag changes, and `ItemPattern::item_text`
  writes it back (the parts joined by `:` with the empty ones at the end left off, then
  `:<word>` per set flag, then `?`). Every other item is kept as typed, so an item the server
  could not read (`due:dat:x:y:z`, too many parts) survives an edit of another row, as Neovim's
  `unread` rule kept it. A part edit also empties each part and flag the change stops applying
  to (`without_what_stopped_applying`: `owner:ref:tables` with its kind set to `text` is
  `owner:text`), and keeps one that did not apply before either, so its problem shows. A row
  that would not read back the same (`a,b` or `x:y` typed in a cell, or a target typed as a
  flag's word) is refused (`RowStop::CannotWrite`: `"a,b" cannot be written in a row: use
  letters, digits and _.`). A blank row is an empty item: `title:text,` is `title` and a blank
  row, and a list whose only row is blank is written ` ` (one space), since `""` is no rows.
  `form_reply` describes each edited list without its blank rows (`BlankRows::left_out_of`, over
  `ListRows::filled`), so a blank row has no problem, stops nothing and is not sent to the plan,
  then puts them back among the items (`BlankRows::shown_in`, `FormItem::blank`).

  A tick (`ticks_after`) works over the boxes the form shows now (`TickBoxes`, `Made`, in
  `domain/picks.rs`): the names the form's `value` ticks, with that box in or out, comma-joined
  in the model's order (`TickBoxes::ticked`). Unticking the last box gives `""`, kept as an
  edited empty, so the plan ticks nothing. A made box is refused (`"log_set" is made already, so
  it cannot be ticked.`).

  A tables edit (`changes_after`) reads the changes as given, else the form's `value`
  (`TableChanges::read`), and sets the pair in its place, else last (`TableChanges::with`, which
  refuses a value with a `,` or `=` in it), or drops it (`without`). A put back
  (`FormBeforeTheEdit::put_back`) is the same whatever is there: it drops the given pair, and
  when the form described without it still has the row `from the record`, gives the proposed
  name as a pair, so it wins over the record (`proposed_over_the_record`); put back twice is
  put back once. A rename to `""`, or to the name the rules propose for the row
  (`renamed`, `proposed_name`), is a put back, so no `Workout.entries=entries` is kept for a
  name nobody changed. A judgement (`judged`) is `inline` or `table`, else a malformed command
  (`a judgement is inline or table, not logs`); `inline` also drops what was given under the
  value's own table (`TableChanges::without_under` over `judged_table_address`: its name and its
  columns' names), which no row has once the value is inlined, as sorcerer.nvim did.

  A tables edit after which the tables no longer lay out, where they did before, is a stop with
  the layout's sentence (`tables_still_laid_out`, comparing `lays_out` before and after): a name
  the pack's form refuses (`Workout.entries=Logs: a name is snake (logs)`), a name another table
  has, an address no row has. Kept in `given`, it would leave the reply with `tables: null` and
  no row to mend it from, for every later edit. A form whose tables did not lay out before the
  edit (a project problem, or bad `inputs` given to `spellbook.form`) takes it, so a put back
  can still mend it.

  A row or box past the end is a stop with the rows counted from 1 (`Fields has no row 3: it
  has 2.`, `row_stop_text`, `tick_stop_text`); an edit that does not fit its input (a row edit
  on a text box, a part the pattern lacks) is a malformed command.

  **A tables input** has `control: "tables"` (`Control::Tables(TablesShown)`, built by
  `FormContext::tables_read` and `usecases/tables_form.rs`). `value` is the changes as given
  (never the record's: those come back as rows marked `from the record`); `record` is
  `FormRecord { path, age, why? }` from `record_seen` (`RecordSeen::age_word`: `none`,
  `current`, `stale`, `broken`; `why` is `record_not_used_text`), null before the root has a
  value; `tables` (left out on a stop, whose sentence is the input's `problem`) holds a
  `FormTable { address, name, proposed, status, note, columns, judgements }` per table, parent
  first. A column is `FormColumn { address, name, proposed, shown, nullable, role, target,
  status, note }` (`shown` from `TableLayout::shown_kind`, `target` empty when it points at
  none); a judgement, listed under its holder's table, is `FormJudgement { address, field, type,
  choice, choices: [{value, label}], status, note }` (`Judgement::word`, `choice_text`).
  `proposed` is the name the rules gave before any rename (`TableLayout::proposed_name`, kept by
  `named`), what an editor puts back. `status` is `status_word` (`rule`, `not reviewed`,
  `chosen`, `renamed`, `from the record`), `note` is `status_text` (`default · not reviewed ·
  alternative: own table`), on every row. A rename back to the proposed name has status `rule`
  (`with_statuses` compares with `proposed`), so a pair that undoes a record's rename reads as
  the rule's. Example (one table, one column):

  ```json
  { "name": "tables", "label": "Tables", "help": "…", "control": "tables", "value": "",
    "record": { "path": ".sorcerer/spellbook/records/workouts.workout.toml", "age": "none" },
    "tables": [{ "address": "Workout.entries.sets", "name": "sets", "proposed": "sets",
      "status": "rule", "note": "rule",
      "columns": [{ "address": "Workout.entries.sets.weight.value", "name": "weight_value",
        "proposed": "weight_value", "shown": "float", "nullable": false, "role": "value",
        "target": "", "status": "rule", "note": "rule" }],
      "judgements": [{ "address": "Workout.entries.sets.weight", "field": "weight",
        "type": "Weight", "choice": "inline", "choices": [{ "value": "inline", "label":
        "inline columns" }, { "value": "table", "label": "own table" }], "status":
        "not reviewed", "note": "default · not reviewed · alternative: own table" }] }],
    "default_uses": [], "optional": false, "problem": null }
  ```

  The form, the plan and `spellbook tables` read the records through the edited view too
  (`Server::records_as_edited`).

  `saved_to_disk` is the part of `changed` the server wrote to disk itself
  (`AppliedGeneration::saved_to_disk`); the rest of `changed` the editor landed, and those are its
  buffers to save. A sync's reply carries the files it wrote the same way.

  A hole's location is `file` everywhere (it is `HolePlace::file`, and `holes.json`'s key);
  `path` is a planned or written file.
- `lenses.rs`: `Server::code_lenses` answers `textDocument/codeLens` (`capabilities()` offers
  `code_lens_provider` with no resolve; `spellbook_server.rs` routes the request). `lenses_in`
  first checks without wiring that the file is under `roots` (`file_under_roots`, as the code
  actions do), then `status_of_root_file(wired, file)` reads the root of the file from the
  buffers (`root_in_file`, which gives a `RootInFile { name, line }`) and its status **asked by
  the file**, not the root's bare name, so two features sharing a name each get their own root
  (`status.root`, the menu value `catalog::Exercise`, is the command's argument). `lenses_of`
  gives two lenses on row `line - 1`: titled `next.text` (or `checking_text` while
  `Server::checking` holds the root; `flow_checked` picks the flow) with arguments `[root]`, and
  `steps` with `[root, "status"]`, both running `spellbook.next`. The status is asked with `IfNoRootInFile::Stop`, so when the project rejects the
  file's root (the same root in two files of one feature) `root_shown` stops instead of falling
  back to another root, and the lens and the lightbulb act on no other root. A file that is not one root,
  a project that is untrusted or has spellbook off, and a status with no `next` give `[]`, never
  an error. The lens carries only the root: the editor, or the server's `Server::next`, asks the
  status again on a click. After a save (`saved`), an apply (`applied`) and at the start and end
  of a check (`check`), the server calls `Client::refresh_code_lenses` (see `lsp.md`).
- `plans.rs`: `PlanCache`, the plans made and not applied (`KeptPlan { plan, versions }`, the
  version of each open document it was planned against: a fix's document, a sync's or a
  generation's open files), dropped after ten minutes by the clock; `take`
  removes the plan, so a plan is applied once.
- `code_actions.rs`: `Server::code_actions`, a finding's fixes as quick fixes (below), then the
  model actions (`model_actions_of`). In an aggregate's file it takes the status of the file's root
  from `status_of_root_file` (`lenses.rs`) and lists `next_action` (the status's `next.text`,
  command `spellbook.next [root]`; when `next.do` is a form it is `spellbook.open [generator,
  given, true]` instead, titled the same, so an old sorcerer.nvim keeps its window), then "what I read", then `step_actions`: each step with a
  generator of each flow, in the flows' order, as `Aggregate: Persistence for Workout (step 2 of
  4)` plus ` · done` or ` · waits for step 1` (`flow_step_title`, the step the next action opens
  as a form left out), then each generator with a root input that is no flow's step, in
  `Generators::all`'s order, as `Spellbook: <generator name> for Workout` (`step_title`); all
  with kind `""` and command `spellbook.open [id, { <root input>: "Workout" }, true]`. The sequence lines are built only when the person opened the menu (`person_asked`: the
  request's `context.triggerKind` is not `Automatic`, and absent counts as invoked), because the
  status works out every root (about 0.3 s at 300 roots in release) and VS Code asks on every
  cursor move. An automatic request, or a file whose status cannot be made, gets "what I read"
  and `generator_actions`, the plain line of each generator with a root input. In a file
  that is not an aggregate, only "what I read" or the reason. The generators are read only when the file is under `roots`. Editors ask on every cursor move, so it first looks without
  the wiring: the findings published on the lines (`findings_to_fix`) and, from the opened
  project and its `model.toml`, whether the file is under `roots` (`model_file_to_read`,
  `is_under_roots`); with neither it answers `[]`, else it builds the wiring once
  (`Server::wired_from`).

  **What I read.** `Server::model` (`commands.rs`) reads every aggregate from the files as the
  editor has them (`aggregates_as_edited`: `project_model_conventions`, `project_tables`, a
  `PlannedView` over `editor_documents`, then `find_aggregates`), so an unsaved field shows at
  once and nothing is cached across edits. It answers by name or path (`model_answer`, a
  `ModelAnswer::{Read, NotAnAggregate, Stop}` with `reply()` and `message()`); with `show` the
  server also sends `window/showMessage` (Info) holding `read_back_with_problems` or the
  sentence. The form and the choices (`Server::form`, `Server::choices`) read the same edited
  view (`view_as_edited`), so the root's lines, its menu and the plan agree. The code action
  (`model_action_of`) is offered anywhere in a file `roots` matches and
  no `exclude` does, when the editor's `only` is absent or holds `""` or `source`: `Spellbook:
  what I read in Workout`, or `Spellbook: why workout.rs is not read as an aggregate` (`root_in_file`
  reads the one file, so the action costs one parse), kind `""`, command `spellbook.model [file,
  true]`. It is a **server** command (in `executeCommandProvider`), unlike `spellbook.fix`, so VS
  Code runs it from the action with no code of its own and shows the message; sorcerer.nvim
  registers its own `spellbook.model` handler, calls the command with `show = false` and draws
  the lines in a float.
- `landing.rs`: who lands which file and the edit that does it. `Server::editor_documents` gives
  the project's files as the editor has them (`EditorDocuments`: each open file's text and
  version, and the unsaved landings), which a generation's and a sync's plan are made over;
  `Server::split_landing(plan, versions)` sorts a plan's files into a `LandingSplit { in_editor,
  on_disk, left_stale }`; `Server::land_generation` and `Server::land_in_the_editor` (a fix) send
  the edit over `Server::send_edit` (`workspace_edit`, `text_edit`, `edit_label`), and
  `changed_since_text` (below).
- `sync_on_save.rs`: `Server::sync_on_save`, `sync_planned` (a sync over the editor's unsaved
  landings) and `republish_region_files`; see "Regions in the editor".
- `marks.rs` (`hole_mark(hole, row)`: the placeholder's span (the whole line when the row no longer holds it), Information, source `spellbook`, code `hole`, message
  `<name> (<kind>): <instruction>`, `data` the generation id), `diagnostics.rs`
  (`file_diagnostics`: `open_holes` for one file, so the same `still_open` search as the command
  line, plus the file's findings; it returns `FileDiagnostics { marks, stops, findings,
  rules_problem }` and `all()` joins the marks and the findings' marks, since the host's
  `publish` replaces a file's whole list; `file_diagnostics_over` reads the text through another
  `CodebaseView`, which an apply uses for the files the editor has not saved yet). `Server::publish`
  keeps each published file's `Finding`s in `published`, which the code actions read,
  `findings.rs` (`finding_mark`: the whole line, Hint, Warning or Error, source `spellbook`, the rule
  id as its code), `project_paths.rs` (`project_relative`: which editor paths are the project's).

After an apply the server publishes each written file's marks and asks the editor to show the
first file with its first hole's placeholder selected (`Client::show_document`). The span comes
from `placeholder_span` (`domain/open_hole_places.rs`, the same match `still_open` makes, as a
byte range); `file_diagnostics` (`adapters/lsp/diagnostics.rs`) reads the file once and builds
both the marks and `stops`, and `mark_files` (`commands.rs`) joins the files' stops, changed files
first, then written ones in written order. `holes_this_plan_wrote` then keeps only the stops whose
`generation` is the plan's id: a fix that changes a file an earlier generation left holes in (the
`command` generator's `todo_field` in a test file) walks none of them, and with no hole of its own
`first` is null and no document is shown. The older holes stay marked. `stops` are the session's tab stops, each hole by line then column, ranges in
protocol positions (0-based, UTF-16); `first` stays for older plugins. Clients never search text
for a placeholder. Spellbook does not know conjure ran: it
sees the placeholders gone on the next save. The editor side is sorcerer.nvim's
`lua/sorcerer/spellbook.lua` (`M.new`, one chain of callbacks: generators, choices, plan, the
float in `spellbook_plan.lua`, apply, then conjure's `conjure.conjure [uri, line]` on the first
hole when `conjure_holes` is set); it knows only the replies above. After the apply, `finish`
says the end line (`M.end_text`: `spellbook: wrote …`, or after a fix `spellbook: fixed … ·
changed N files`, naming the changed files no window shows, from `not_shown`, as `· x.py not
shown, unsaved`) whether or not a session starts, then hands the stops of the opened file to
`spellbook_holes.lua` (`M.start`), unless the reply's `holes` has no placeholder to fill: one extmark a stop
(UTF-16 converted to bytes, gravity set so typed text stays inside), buffer-local `<Tab>`/`<S-Tab>`
in insert and select mode, each stop selected in select mode the way Neovim's `vim/snippet.lua`
does it. A reply without `stops` (an older server) gets the old end line, so `stops`' fields
`file`, `name`, `instruction` and `range` are part of the contract too. The plugin draws a hole,
a rule finding (source `spellbook`, code the rule id) and a conjure mark (code `change`) by their
`source` and `code` alone (`signs.lua`, `place_marks`), and `:Spellbook check` reads
`spellbook check --json` (`findings[{rule,file,line,severity,message}]`, exit 0/1, 2 = could not
run) into the quickfix list (`M.check`): those fields are part of the contract.

### A fix in the editor

The server offers a fix; the editor runs it through the same `plan` and `apply` as `new`.

1. **The offer.** `textDocument/codeAction` (`code_actions.rs`) reads the findings published for
   the file (`Server::published_findings`, no new check) on the range's lines, and for each one
   `fixes_for` gives the rule's fixes. Each becomes a `CodeAction { title: "spellbook: <label>",
   kind: quickfix, isPreferred: true on the very first, diagnostics: [the finding's mark], command:
   { command: "spellbook.fix", arguments: [{ generator, inputs, missing, fix: { file, line, rule,
   index, label, version: null } }] } }`. An untrusted or switched-off project, rules that do not
   load, or `context.only` without a quick-fix kind give `[]`. `spellbook.fix` is not in
   `executeCommandProvider`: it is the editor's own command, which asks for `missing`, sets
   `version` to the document's version, and enters the `new` chain at the plan.
2. **The plan.** `spellbook.plan [generator, inputs, fix]` calls `plan_fix` (the fix's own
   generator plans; `generator` only names it) and keeps the plan with `fix.version`.
3. **The landing.** `spellbook.apply` on a plan with changed files, for an editor that can apply
   edits (`Client::can_apply_edits`), sends one `workspace/applyEdit` labelled `spellbook:
   <label>` (through `Client::apply_tool_edit`, so lackey does not triage its lines): a `TextDocumentEdit` per changed file, whose edits are the file's `changes` (whole
   lines, so column 0, except past an open last line, `text_edit`), the fix's file carrying
   the kept version and the others none. The apply is answered only in the edit's reply
   callback: applied, `Server::applied` runs `apply_plan(…, ChangesLanded::ByTheEditor)` (new
   files, record, holes), publishes the changed files' marks read through a `PlannedView` of
   their planned text (the editor has not saved them) and the written files' from the disk,
   opens the first hole, and replies as for `new` plus `changed`; refused, it replies
   `{ stop: changed_since_text }` and nothing is written. An editor that cannot apply edits gets
   the command line's path (`ChangesLanded::NotYet`, `write_changed`), said once with
   `spellbook: your editor cannot apply edits; changed files were written to disk`.

**A generation applied from the editor** (`spellbook.apply` on a plan with no `fix`) lands each
changed file where the build can see it. `commands.rs::Server::planned_generation` plans over
`editor_documents` (an open file's unsaved text) and keeps the version of each open file the plan
changes. `landing.rs::Server::land_generation` splits the plan with `split_landing`: (1) a changed
file open but with no version kept (opened after the plan) stops the apply, nothing written; a
changed file not open that the disk no longer holds as the plan saw it stops it too, before the
editor is asked for anything (`first_changed_file_refused` over `split.on_disk`,
`refused_on_disk_text`), so a refusal cannot follow the editor's yes and leave a half-applied
generation; (2) with no changed file open, `Server::applied` runs `apply_plan(…, ChangesLanded::NotYet)`, the
changed files written to disk with `write_changed`; (3) otherwise only the open ones go in the
`workspace/applyEdit`, each tied to its version, and on the editor's yes `applied` runs
`apply_plan(…, ChangesLanded::ByTheEditorOnly(paths))`: the files not open are written to disk, the
new files written, and one generation recorded. Before this split every changed file went in the
edit, and Neovim's handler loaded each file it had not open into a hidden, modified buffer: the
crate on disk missed every `mod` line until the person found and saved them (friction #7). A fix
still lands every changed file in the editor (`land_in_the_editor`): its own file carries the
version the editor gave.

`spellbook.model` in VS Code is the extension's own command (`src/spellbook/modelDocument.ts`;
`OWN_COMMANDS` in `start.ts` keeps the client from registering the server's one): the code action
"what I read" runs it with `[path, true]`, and the handler asks the server again with `show =
false`, so no message appears, and `modelDocument` (`modelView.ts`, pure) makes the text: the
`lines`, a blank line, `problems:` and each problem indented, with the problem lines kept for the
warning colour; a `not_aggregate` or `stop` is a sentence. The text is served as the read-only
document `spellbook-model:/what spellbook read in <name>`, opened beside the code. Its e2e case
runs on `test/fixtures/model-project/` (a `model.toml`, `tables.toml` and one aggregate), in its
own `model` suite of `test/e2e/run.ts`.

The VS Code side is `editors/vscode/sorcerer/src/spellbook/`, part of the one extension (see
[Editor keys](lsp.md#editor-keys) for its layout), the same contract in TypeScript; file names
below are in that folder. `start.ts` (`startSpellbook(context, shared, binary)`) starts one
`spellbook lsp` per workspace folder and registers the commands. `newFlow.ts` (`newFlow`) is the story over two seams, a `Server` and an `Asker`: the four
commands, sent by `newCommand.ts` (`serverOf`) as `ExecuteCommandRequest`s to the folder's own
client, never through VS Code's command registry (`chosenGenerator` leaves the sequence rows
of `spellbook.generators` out, `withInputs`: no checklist yet, and they have no `inputs`). The
client does register the server's listed commands in the registry (a code action's
`spellbook.open` runs through it), except an id the extension registers itself: the server's
`spellbook.check` is the extension's own Spellbook: Check, a second registration throws and ended
the client, so `keepOwnCommands` in `start.ts` drops it (`OWN_COMMANDS`; add an id there when
a server command takes the id of an extension command); `asker.ts` is the Asker of VS Code's pickers, and
the e2e swaps parts of it (`useAsker`). The plan preview is `planPreview.ts` (`PlanPreviews`, a
content provider for the scheme `spellbook-plan`, one read-only document per new file, coloured by
VS Code from the path, under a QuickPick of Apply, Cancel and the files). After the apply,
`newCommand.ts` (`finish`) gives the opened file's `stops` to `holeSession.ts`
(`startHoleSession`): `holes.ts` (`snippetFor`) turns the lines from the first stop to the last
into one snippet with each stop as `${n:…}`, put back over the same lines with
`editor.insertSnippet` (`keepWhitespace`), so the session is VS Code's own snippet mode; the
status line follows the stops with `shifted` and `stopAt` (also `holes.ts`). `checkCommand.ts`
runs `spellbook check --json` into the `spellbook check` diagnostic collection, leaving out open
files (the server shows those). `holeMarks.ts` draws the hole look from the marks' `source` and
`code` (`marks.ts`, `holeRanges`). Both clients read `stops`, `first`, the hole mark's
`source`/`code` and the check JSON: the contract.

A fix runs through the same chain. `fixCommand.ts` registers `spellbook.fix` (the code action's
command: the editor, not the server, runs it), `spellbook.fixHere` (`ctrl+m b f`, which asks
`vscode.executeCodeActionProvider` for the cursor's line and runs the first `spellbook.fix`
action, `fix.ts` `preferredFix`) and `spellbook.fixThis` (`ctrl+m f`, fix this: `fix.ts`
`fixThis` picks the spellbook fix, else the one preferred quick fix of another server, else the
quick-fix menu, leaving out scry's, conjure's and lackey's actions, which fix nothing).
`holesCommand.ts` registers `spellbook.holes` (`ctrl+m b h`): `spellbook holes --json` in the
folder's root, read by the pure `openHoles.ts`, in a QuickPick that opens the hole picked. `fixHere` refuses a dirty buffer (`dirtyText`), then calls
`flowIn` (`newCommand.ts`) with a `Given` that carries the action's `generator`, `inputs`,
`missing` and `fix` with the document's `version` filled in (the action has `version: null`):
`newFlow` asks only the `missing` inputs and sends `spellbook.plan [generator, inputs, fix]`
(`fix.ts` `fixRequest`). `planPreview.ts` shows a `changed` file as `vscode.diff` of a
`spellbook-plan-before` document (its text on disk, read under the folder) against the
`spellbook-plan` one; `plan.ts` (`planTitle`, `fileItems`) words the `~ path (+a −r)` rows and the
`fix ... · 2 files changed` title. The apply is `client.sendRequest(ExecuteCommandRequest)`, which
does not stop the language client answering the server's `workspace/applyEdit` meanwhile: that
request is what the apply waits for. `finish` then says `fixedText` (`fix.ts`) and starts the hole
session even in a changed file, which is unsaved by then. The end line is said whether or not a
session starts; with one it counts no holes (`holesOnEndLine`, `holes.ts`), since the session's
line says them. `fixedText` names the changed files no tab holds (`notShown` in `fix.ts`, over
`inATab` in `fixCommand.ts`, which reads `vscode.window.tabGroups`).

The fix actions are `kind = "quickfix"` with `isPreferred` on the first (`fix_action` in
`adapters/lsp/code_actions.rs`); conjure's are `refactor.rewrite`. VS Code orders the menu by that.
Neovim does not: `vim.lsp.buf.code_action` lists each client's answers in client order, so
sorcerer.nvim's `lua/sorcerer/code_actions.lua` wraps `vim.ui.select` (`M.wrap`, re-applied on every
`LspAttach` in `M.setup`) and, for `opts.kind == "codeaction"` only, reorders the items with
`M.ordered`: each client's quick fixes as one block (`ctx.client_id`; its preferred ones first,
`preferred_first`), the blocks that start with a preferred fix before the others, each in the
order the clients came; then the rest in its order. A group by kind alone let a second server's
preferred fix (Ruff's `Organize imports`) sit between spellbook's two. No server is named;
`fixes_first = false` skips it.

In sorcerer.nvim the fix is `lua/sorcerer/spellbook.lua` `M.fix(arg, ctx)`, registered as the
client's `commands["spellbook.fix"]` in `M.attach` (`vim.lsp.start`'s `commands`), so a code action
with that command runs in the editor and never goes to the server. It refuses a modified buffer
(`dirty_text`), sets `fix.version` from `vim.lsp.util.buf_versions`, and runs the New chain
(`ask_inputs` with `only = missing`, `make_plan` with the `fix` argument, `spellbook_plan.show`,
`apply`). The apply is a plain `executeCommand`: the plugin registers no `workspace/applyEdit`
handler and never blocks on a request, so Neovim's default handler lands the server's edit while the
apply is pending and answers it (`util.apply_workspace_edit`: one undo step a buffer, buffers left
modified; a `version: null` is `vim.NIL`, which that function accepts). `spellbook_plan.lua`
(`M.lines`, `M.title`) draws `~ path (+a −r)` rows and each hunk with `DiffAdd`/`DiffDelete` line
highlights. `keys.lua` binds `spellbook_fix` (`<leader>mbf`) to `M.fix_here`, which asks
`vim.lsp.buf.code_action` for the first `spellbook.fix` quick fix on the line (`:Spellbook fix
k=v` is the same with answers); the common `fix` (`<leader>mf`, `fix_this` in `keys.lua`) asks
every client on the buffer for the line's quick fixes (`M.actions_on_row`) and runs `M.fix_here`
when one is a spellbook fix, else the line's preferred quick fix. `M.check(files)` runs
`spellbook check --json [files]` (`<leader>mbk` is `M.check_file`, the current file) and
`M.holes` runs `spellbook holes --json` (`:Spellbook holes`, `<leader>mbh`), both into the
quickfix list through `spellbook_json`.

### Regions in the editor

A save keeps the owned files and regions (`Server::saved` in `server_state.rs`: `forget_landing`, then
`sync_on_save(path)`, then `republish` of the saved file and `republish_region_files`, every other open
file a region's `instances` name, since a file written or deleted makes another file's block stale or
fresh). `sync_on_save` (`adapters/lsp/sync_on_save.rs`) reads as its steps:

1. `wired_for_commands`: nothing in an untrusted or switched-off project.
2. `sync_planned(wired, Refresh)`: `plan_sync` over a `PlannedView` of `Server::landing_texts`
   overlaid with `open_documents` (each open file the disk still holds, with the text and version
   the editor last reported), so an open region file is planned from what its buffer holds,
   unsaved changes included, and a landed edit is not planned twice. It returns an `EditorSync {
   plan, versions }`: the version of each open file the plan read.
3. A `PlanStop` (broken markers, a `regions.toml` or `owned.toml` that does not load) is
   `say_once` with `plan_stop_text`; each owned file the sync leaves (`EditorSync.left`) is
   `say_once` keyed by its path and sentence (`say_owned_left`), so a root half typed is said at
   the first save and not at the next; an empty plan says nothing more. After the `sync_on_save`
   check, `without_unsaved_owned_files` takes out each owned file whose buffer is not the disk's
   text (the person's unsaved typing), said once per buffer text (`say_unsaved`), so a save of
   another file never writes over it.
4. `[spellbook] sync_on_save = false` (`spellbook_config`): `say_once` `spellbook: N region(s) out of
   date; run spellbook sync`, and the blocks are left for their findings, which the republishing of
   step 6 shows on open region files.
5. `split_landing(plan, versions)` (`landing.rs`) gives a `LandingSplit`: a file the editor has open with a version
   (and only for an editor that `can_apply_edits`) goes to `land_in_open_files`, one `send_edit`
   labelled `spellbook: sync region NAME` with each document tied to that version, so the editor
   refuses a buffer that moved on; the answer `applied` records the sync (`record_landed_sync`,
   `apply_plan(…, ByTheEditor)`, a `generations.jsonl` line whose generator is `sync`), says
   `spellbook: synced region NAME in FILE (+a −r)` per file (`synced_text`; an owned file
   `spellbook: wrote NAME again (+a −r)`, or, when it is the file just saved, `NAME is spellbook's:
   written again. Change <made_from> or the template instead.`) and republishes from the landed text;
   a refusal (`send_edit` already forgot the landing and republished from the disk) says `… was
   not synced (the editor refused the edit); run spellbook sync`. A file not open goes to
   `write_region_files`: `apply_plan(…, NotYet)`, `write_changed` onto the text the plan saw, the
   same line per file. An open file with no version known is never edited through the editor: it
   is said not synced and keeps its `region-stale` finding (`left_stale`).
6. `saved` republishes, as above.

`Server::send_edit(plan, versions, answered)` (`landing.rs`) is the one sender of a plan as an edit:
it remembers the landing texts, sends `workspace/applyEdit` labelled by `edit_label` (`spellbook:
<fix label>`, `spellbook: <generator>`, or for a sync `sync_label`: `spellbook: sync region NAME`, the
names from `region_names`, and `write FILE again` for each owned file), forgets the landing on a refusal, and runs `answered(server, plan, applied)` on the
main loop; `land_in_the_editor` (an apply) and `land_in_open_files` (a save) both use it.

The quick fix: `code_actions.rs::offers_for` gives a region's or an owned file's finding
(`is_kept_by_sync`) the built-in `built_in_fix_offer` (the same one `check --json` prints), so `region-stale` offers `spellbook: Sync
region NAME` and `region-not-set-up` `spellbook: Set up region NAME`, each a `spellbook.fix` with
`generator: "sync"`, `inputs { region, file[, mode: init] }` and `missing: []`. `commands.rs::plan`
sends the generator `sync` (`SYNC_GENERATOR`, `usecases/sync_regions.rs`) to `Server::planned_sync`,
which picks `SyncMode` from the inputs and calls `sync_planned`, keeping the plan with its versions
(`KeptPlan { plan, versions }`; a fix's plan keeps the fix's document version the same way). Its
apply is `apply_sync`, the same `split_landing` as a save: the files not open are written to disk at
once, the open ones land as one edit tied to the versions the plan read, and the reply (`changed`,
no holes) waits for the editor's answer; a refused edit is a stop naming the file.

The clients learn one word. VS Code: `plan.ts` words a file with `region` as `~ path · region NAME:
+a −r` (`set up, N items` with `set_up`) and a sync's title (`spellbook: sync · 1 file changed`);
`newFlow.ts` takes the generator `sync` without asking the server for generators (`SYNC_GENERATOR`)
and ends a sync with no files with `syncedText` (`spellbook: regions up to date`, then the notes);
`syncCommand.ts` registers **Sync regions** (`spellbook.sync`, `ctrl+m b s`) as `flowIn` with
`{ generator: 'sync' }`; a region's quick fix goes through `fixCommand.ts` unchanged. The server's
`window/showMessage` is taken over after the client starts (`start.ts`,
`showMessagesInPlace`): `messages.ts` (`messagePlace`) sends the save's `spellbook: synced region …`
lines to the status bar and every other message to a notification of its level. sorcerer.nvim:
`spellbook_plan.lua` (`changed_text`, `M.title`) words the same rows; `spellbook.lua` `M.sync`
(`:Spellbook sync`, `keys.lua`'s `spellbook_sync`, `<leader>mbs`) and `M.fix` for a `sync` argument call
`planned_sync`, which plans `["sync", inputs]`, says `regions up to date` for no files, refuses a
region file whose buffer is modified (`dirty_text`), and shows the float; the save's edit and
message need nothing (Neovim's own `workspace/applyEdit` and `window/showMessage` handlers). The
contract grows by `files[].region`, `files[].set_up`, `notes`, the two finding codes with
`region`/`added`/`removed`, and the generator name `sync`.

## A check

`spellbook check` (`cli/check.rs`) and the server share one path:

1. `Wired::checking()` (`adapters/checking.rs`) reads `.sorcerer/spellbook/rules.toml` fresh
   (`load_rules` → `parse_rules`, so a bad file is a sentence, not a panic) and `[spellbook]`, lays
   `[spellbook.rules]` over the rules (`with_project_settings`: `Checking.rules` is what runs,
   `CheckDeps.off` the ids turned off, which `allow_warnings` still counts as known), reads
   `baseline.toml` (`load_baseline`), and builds a `QueryRules` over the project's `CachedGrammars`.
2. `check_files(deps, files)` (`usecases/check_files.rs`), for each file: skip it when it matches
   `[spellbook] exclude`, has no language (`Grammars::for_path`) or is not text; keep the rules whose
   `files` pattern matches and no `exclude` does (`Rule::applies_to`), less those whose
   `except_written_for` (`WrittenFor::SharedAggregate`) skips it: `WrittenForShared::read` lists
   every `[steps.*] files` of each record (`CheckDeps.records`, the `Records` port) saying
   `shared = true` whose root the model read now (`aggregates_now` over `CheckDeps.model`, a
   `ModelSources { shapes, read }` that `adapters/checking.rs::model_now` fills) also reads as
   shared in that feature (`model_disagrees`); read only when a rule needs it. A broken record,
   or one the model does not confirm, skips nothing and becomes a `record-unreadable` or
   `record-stale` warning on the record (`broken_record_warnings`, `record_warning`); ask the `RuleRunner` for raw
   findings; keep one a line for each rule; read the file's allow comments (`allow_comments` over `RuleRunner::comments_in`, the parser's comment nodes, so text in a string is never one; with the
   language's `CommentMarks`: the start right before `spellbook:allow`, and a closing `-->` taken off the reason) and drop each finding one names (`silencing`: its line or the one
   above); add an `allow-without-reason` or `unknown-rule` warning on each comment that needs it; add
   the regions' findings; sort; mark the baselined ones (`Baseline::marked`); then
   `ReportStore::replace_files` keeps just those files' findings in `report.json`. The rules' half is
   `rule_findings_of_files`, the regions' `regions_out_of_step(deps, files)`.
3. `check_project` (`usecases/check_project.rs`) is the same over `view.glob("**")` less
   `.sorcerer/` and `.git/`, and `replace_all`. `check_since(deps, rev)` (`usecases/check_since.rs`)
   takes `view.changed_since(rev)` (still on disk), runs `rule_findings_of_files` on them, marks the
   baselined ones over those whole findings (`marked_unchanged_first`, the untouched lines first, so a
   pasted copy is the new one), then keeps a finding when its line is in
   `added_lines(text_at(rev), text)` (`domain/change.rs`, a line diff with `\r\n` folded; a file
   absent at `rev` is all new), adds `regions_out_of_step(deps, None)` (every region) and sorts; it
   writes no report. `check_texts(deps, texts)`
   (`usecases/check_texts.rs`) lays the texts over the view as a `PlannedView`, runs
   `rule_findings_of_files` on their paths with `CheckDeps { view, ..deps }`, sorts and marks; no
   regions, no report. It is what `check --texts` runs for conjure.
4. `QueryRules::findings_in` (`adapters/query_rules.rs`) parses the file with `Loaded::parse`,
   compiles each rule's query once for each language (`sorcerer_core::domain::query::compile`, which
   refuses predicates tree-sitter would skip; the cache is per `QueryRules`, so per command or per
   save), refuses one with no `@finding` capture, and reports each capture's start line and text
   (`findings_of`). When a rule has `except_annotated` (`Rule::except_annotated`, a `Regex`
   compiled when the rules load), `annotated_items` reads the file's annotated items once, through
   core's `Captures::annotated` (`domain/captures.rs`: an `AnnotatedItem`, the item and the
   annotation's text, for each `@annotation`/`@annotated` pair of the language's
   `annotations.scm`), and `findings_outside_annotated` drops each of that rule's
   findings whose span lies inside an item an annotation matching the regex marks. A file whose
   rules have no such key skips that read: it runs every query file of the language.

The server's `file_diagnostics` calls `check_files` for the one file, so a save refreshes the report
and the findings; a rules file that does not load is said once with `Client::say_once`.
`lsp/findings.rs::finding_mark` makes an existing finding a Hint ending ` (existing)`.

`cli/rules.rs` (`spellbook rules FILE [--json]`) lists `Rule::applies_to` of the rules `checking()`
loaded (turned-off ones are not in them): id, severity, message, why. Conjure's `SpellbookChecker::rules_for`
reads it to tell its writer the rules up front.

`cli/check.rs` turns the flags into a `CheckScope` (`Project`, `Files`, `Since`, `Texts`, the
last read by `texts_to_check` from the `--texts` file or standard input, refusing a path that is
absolute or climbs out; its findings offer no fixes) for `check`, and
`--baseline` into `record_baseline`: `check_project`, `Baseline::of`, `change_to` the old one,
`write_baseline`, and `baselined_text`. `is_blocking` (an error not existing) sets the exit code;
`verdict_text` counts the existing; a whole-project check adds the paid-off line from `change_to`.

## Reading a model

Spellbook reads the domain model (a root, its owned types, its references) from plain code
through the same seam as anchors: the language's query captures, never its node names.

- `ports/shapes.rs`: `Shapes::read(file, text) -> Option<FileShape>`. `None` when no language
  covers the file, or its language has no `@shape.type` capture or no `[shape]` table. The text
  is passed in, so an editor's unsaved buffer reads the same as a saved file.
- `adapters/query_shapes.rs`: `QueryShapes` over `Grammars` (the wiring's `Wired.shapes`). It
  runs `Captures::of` and groups the captures by which node holds which (`ShapeReading`):
  `anchored(capture)` merges every match holding the same node (so optional captures from two
  matches add up) and drops whatever sits inside a `@shape.nested` node. A field belongs to the
  type around it unless a variant is around it too; a parameter and a receiver belong to the
  method around them; a method belongs to the type `@method.of` names.
- `domain/file_shape.rs`: the language-free result, `FileShape { types, nested, imports, words }` (`nested`
  names the types inside a module or function, so a field using one can say so; `imports` holds
  the `@import.path` captures squeezed, which `target_found` reads; `words` is the
  `[shape]` table, so a sentence can write `Vec<Entry>` in the file's language), with `TypeShape { name,
  public: Visibility, generic: Generics, form: TypeForm::{Struct, Enum}, methods }`,
  `FieldShape { name, public: Visibility, type_text }` (the `@field.public` capture, read by
  `named_by_place`), `MethodShape { receiver: Receiver::{Changes, Consumes, Reads, None}, params,
  returns, result, generic }`. `ShapeWords::of(language)` reads the `[shape]` table, squeezing
  whitespace out of every word; `ShapeWords::receiver` matches the receiver against `changes` and
  `consumes` as patterns (`pattern_holes`, so `&'{}mutself` takes any lifetime). A receiver
  written with its type is a parameter node too; `method_shape` leaves it out of the params. `TypeText::read(text, words)` squeezes the type, takes the
  `optional` and `many` wrappers off from the outside in (`unwrapped`, by `pattern_holes`, which
  fills each `{}` with a balanced stretch), and keeps the last path segment as `core`;
  `GenericArgs::Unknown` marks a core that still has `<…>`. `ShapeWords::result_of` splits a
  return type by the `result` pattern.

The capture names are constants in `sorcerer_core::domain::captures` (`SHAPE_TYPE`, `FIELD`,
`METHOD`, `PARAM`, …), with the table in that module's doc.

### From shapes to an aggregate

- `domain/model_conventions.rs`: `read_model_conventions(text)` reads `model.toml` (`MODEL_FILE`)
  key by key, refusing an unknown one with `unknown_key_text`. `ModelConventions { roots,
  exclude, id, reference, owner, kinds: KindColumns, rebuild, stored, constructor, edit,
  fields: Option<FieldsRule> }` (`constructor` and `edit` are names, `None` when the key is left
  out; `fields_rule` takes only `"public"`, giving `FieldsRule::Public`); `roots` and `exclude`
  are `PathPattern`s, `roots` must have the `{feature}` slot (`FEATURE_SLOT`). `Convention` is a
  one-slot template read both ways: `written(name)` and `matched(type_core)`.
  `check_against(tables)` refuses a `kinds.table` that `tables.toml` lacks.
- `domain/aggregate.rs`: `root_of(file, shape, conventions)` finds the one public, non-generic
  struct with a field of its own id type that no other type in the file reaches
  (`is_reached_from_another`; a child with its own id is owned), or says why not
  (`NotAnAggregate::{NoRoot, TwoRoots, Generic, SameRootInFeature, NoShapes, NotUnderRoots,
  Excluded, Unreadable}`). `Aggregate::read(file, feature,
  shape, &ModelRules)` builds the rest; `ModelRules` carries the conventions, the kinds rows, the
  `RootIndex` (every root's name → its features, and `sharing_of(feature, name)`, a
  `SharedTarget::{Yes, No, Unknown}` from `root_sharing`: no plain field of the `owner` type) and
  an `is_file` check for `stored`. The `Reader` knows its own root's sharing (`own_sharing`), so
  `sharing_of_target` gives a reference to a type of this file its root's, and another file's
  root the index's; every `Target` carries `shared`, and `is: TargetIs::{PartOfThisAggregate,
  Root}`. `defined_here` (`Here::{Defined, Elsewhere}`) decides both and `target_found`: a type
  this file defines, named bare (neither path-qualified nor imported, by `path_of`); an import
  or a path wins, so such a reference resolves through the index. A part is a type defined here
  other than the root (`root_name`). `root_sharing` counts an owner field in any wrapper or enum
  variant (fail toward one person's); `Aggregate.sharing` keeps that one answer, which the
  datum's `shared` and the record's `shared` (`record_step.rs`) both give. An optional owner is
  read as `Role::Owner` (`Owner.presence`), and `aggregate_text.rs::owner_text` adds its note. Inside,
  `Reader::type_reading` classifies one type: `wrapping` first (the generic-argument, optional
  list and two-wrapper sentences), then own id, owner, kind (`KindIndex`, the kinds table read
  backwards by the `type` cell's core and the `also` words, first key wins; it also keeps
  `types_shown`, the type cells as written, which `not_understood_text` lists), owned (unless
  `is_id_of_a_type_here`: an id newtype written in the file is never walked), reference
  (`reference_reading`, `target_found`: a type in this file is in this feature; a name in several
  features is settled by a segment of `path_of`, the path as written or the import ending in the
  bare name), then a module's type or not understood. `walk_owned` walks depth first from the
  root (`visit`, `follow`), so only types the fields reach are owned; a type on the path to its
  holder is a problem, a type already read is not read again. `type_problems` adds an owned
  generic type, a struct without `rebuild`'s function, and (`private_fields`, under
  `FieldsRule::Public`) one problem per struct field whose `FieldShape.public` is `Private`,
  worded by `private_field_text` with the first of `ShapeWords.public`. Enum variant fields are
  not checked. `changing_methods` keeps public methods
  whose receiver changes, or consumes and returns `itself`; `params` reads each parameter as a
  field (a `ModelParam` has its `target`, `held` and `presence`, given as `many` and `optional`),
  except that one whose bare type is the language's `ShapeWords.position` (`is_position`, from
  `[shape] position`) is `Role::Position` (`position_reading`; only parameters, so `table_rules`
  treats a field of that role as not understood). `model_method` gives each method its
  `MethodReach` from the walked types (`changing_methods` takes them, so `read` walks first), `error_of` takes the result's error core and
  `error_variants` reads that enum's variants when the file defines it (`ErrorVariant { name,
  data }`). `constructor` gives `ConstructorRead::{NotLookedFor, Missing { name }, Found(ModelConstructor)}`:
  a public, receiver-less function of `constructor`'s name that `makes_the_root` (itself or the
  root's name, bare or as the result's value). `edit_of` keeps `edit`'s name when a changing
  method has it. A field or parameter problem (`param_problems`, for methods and the
  constructor) is a `ModelProblem`; it never makes the file "not an aggregate", and neither does a
  missing constructor.
- `domain/aggregate_paths.rs`: paths down an aggregate, facts a template places things by.
  `MethodReach::of(params, types)` gives `acts_on` (the deepest part whose id a parameter takes,
  `deepest`, by `ModelType.depth`, the last on a tie), `counts` (the list its one position counts
  in: `positions_counted` gives each position's; `list_counted` matches the parameter's name to
  a list of the acted-on part, or the root, by name, plural or item type (`names_the_list`, over
  `lists_of`, which reads a variant's fields too), and only for the root, when the name names no
  list anywhere, takes its only list) and `path` (`MethodPath::{OnOnePath, Scattered}`,
  `path_of`: every part id is the acted-on part or one holding it (`holders_of`, by each type's
  first `parent`), none twice, the part not inside a variant (`is_inside_a_variant`), at most one
  position, its list clear). `id_path(name, types)` is a type's holders with an id field
  (`has_its_own_id`, a variant's fields included), outermost first, the root left out. Neither decides where a form goes: the pack's template does.
- `domain/aggregate_datum.rs`: `Aggregate::datum()` is the model as templates read it (a `Datum` record: `name`, `feature`,
  `file`, `id`, `owner`, `shared`, `types[]` root first with `parent`, `parent_field`, `many`,
  `optional`, `depth`, `form`, `variants[]`, `fields[]`, `values[]`, `owns[]`, `references[]`; the
  root's own `fields`, `values`, `owns`, `references`; `all_references[]` with `in` and `variant` (`Aggregate::all_references` gives `HeldReference
  { holder, variant, field }`, a type's own fields then its variants', `address()` by type); `methods[]`
  with `params[]`, `returns`, `error`, `error_variants[]`, the flag `edit`, and from its
  `MethodReach` `acts_on`, `counts` and the flag `one_path`; each type gets `id_path[]` (`{ name }`
  records, `id_path_datum`); a parameter also has `part` (its target when that is a part); `edit`; one
  `constructor` record (`constructor_datum`, every part empty without one); `problems[]`).
  `target_parts` gives a field's and a parameter's `target`, `target_feature`,
  `target_shared` and `target_part`; `params_datum` and `error_variants_datum` serve methods and the constructor. Templates cannot recurse, so the nested
  model is a flat `types` list whose items name their parent. `Aggregate::json()` is the same
  record as JSON (`datum_json`), for `--json` and the editor.
- `domain/aggregate_text.rs`: `read_back_text` (design §6.2's screen: `head_line`, `root_line`,
  `constructor_line`, `held_lines` recursing into each owned type at `nested_line`'s indent
  through `inside_lines`, which puts the type's own values first as a `fields` line, from
  `values_of`; `reference_text` adds the target's sharing; `method_lines` puts one
  `method_text` per line, with `· refuses …` and `· used by update` on the edit method), `problem_lines` and
  `not_an_aggregate_text`.
- `usecases/find_aggregates.rs`: `find_aggregates(view, shapes, conventions, tables)` takes every
  file `roots` matches and no `exclude` does (`files_under_roots`, `feature_of`), reads its shape
  from the view's text (an editor's view gives unsaved buffers), builds the `RootIndex` from every
  file's roots first (`roots_named_in`: the root with its sharing, or the names of a `TwoRoots`
  or `Generic` file with `Unknown`, so a reference to them resolves), then reads each `Aggregate` against it, and
  `one_root_name_per_feature` turns two files of one feature with one root name into
  `SameRootInFeature`. `FoundAggregates` answers
  `aggregates()`, `named(name)` (a bare name, or `feature::Name` with `FEATURE_SEPARATOR`;
  `NameStop::{Unknown, Ambiguous { spellings }}`), `at_path(path)`, `name_stop_sentence`,
  `choices()` (`RootChoice { value, label }` by feature then name, the value spelled with its
  feature when two features share the name) and `not_aggregates()`.

### The model in templates

- `domain/model_schema.rs`: the datum's parts as constant tables, `Schema { called, parts }` with
  `Part::{Value, Flag, List(&Schema), Record(&Schema), KindKey}`: `ROOT`, `TYPE`, `FIELD`,
  `REFERENCE`, `VARIANT`, `METHOD`, `PARAM`, `ERROR_VARIANT`, `PART_NAME` (an item of
  `TYPE.id_path`), `CONSTRUCTOR` (`ROOT.constructor`
  is the one `Record` part; `record_of` and `list_of` name what a part holds), `PROBLEM`.
  `KindKey` marks text that is a key of `model.toml`'s kinds table (`FIELD.kind`, `PARAM.kind`,
  so `root.constructor.params[].kind` too), so a template may look it up. A test (`the_model_schema_has_every_part_of_the_datum`) walks a real datum
  against it, so the two cannot drift. `KIND_IN_USE` (one `KindKey` part, `kind`) is the item of
  `ROOT.used_kinds` and `LAYOUT.used_kinds`; `text_part_names` lists a record's text parts (what a
  `distinct` may name).
- **The kinds in use.** `model_conventions.rs`'s `KindColumns::import_column` is `model.toml`'s
  `kinds.import` (checked in `ModelConventions::check_against`: every row has the column).
  `KindOrder::of(columns, rows)` keeps each kind's import cell; `KindOrder::used(kinds)` gives the
  kinds once, empty ones left out, sorted by (import text, key): byte order, the order a formatter
  sorts import lines in, so a written file's imports are already where the formatter puts them.
  `Aggregate::read` stores the order (`Aggregate::kind_order`) and `tables_by_rule` copies it into
  `TableLayout::kind_order`; `aggregate_datum.rs` gives `used_kinds` from every field of every type
  and variant (`Aggregate::all_fields`), `table_layout_datum.rs` from every column
  (`column_kinds`), both through `used_kinds_datum`.
- `domain/template_checks.rs`: `model_record` names the record a path's root is (a root input, or
  a loop item whose list, read with the loops outside it, ends on a model list), `model_end`
  walks the steps through the schema (a `Record` part goes on to its own parts), `model_path` refuses a bare record (`bare_record_text`),
  a list or a flag in a value node (`PathUse::Written`, from `written_paths`:
  `list_written_text`, `flag_written_text`), and `no_such_part_text` a part the record lacks.
  `key_is_checked_against` accepts a lookup's key when it is a list item's part `keys_of` checks
  against the table, or (`model_key_is_a_kind`) a model path ending on a `KindKey` part looked up
  in the table `model.toml`'s `kinds.table` names; any other model key is `not_a_kind_text`.
  At generation an empty key (an id's `kind`) stops in `sorcerer-core`'s
  `Lookup::empty_key_text`, which names the record by its `address` part (`Workout.entries`):
  `aggregate_datum.rs` gives every field and parameter one. `loops_walk_lists` finds each loop's list
  where `walk_paths` meets it (by address, so the loops around it are known) and accepts a list
  input or a path ending on a model list; `distinct_part_problem` then refuses a `distinct` part
  that is not one of the items' text parts (`item_text_parts`: a picks input's or a model list's
  schema, `text_part_names`; a list input's pattern parts, `ItemPattern::text_parts`).
  `model_end` lets a `[key]` follow a list whose items have a `name` part (the item picked by
  name is a `Record` of the list's schema) and refuses it on any other list
  (`items_without_names_text`).
- `domain/generator_checks.rs`: `no_query_is_named_roots`, `roots_have_a_model` (from
  `enums_name_queries_over_earlier_inputs`, which also refuses an `optional` root input; `has_query` lets `query:roots` and
  `must_exist.query = "roots"` through when `model.toml` is there), and
  `except_names_keys_of_the_menu`.

### From an aggregate to tables

`TableLayout::propose` (`domain/table_layout.rs`) is the only way to a `TableLayout`, so a
template never sees tables that broke the rules. Its story:

1. **The tables by rule** — `tables_by_rule` (`domain/table_rules.rs`): `Rules::type_table` lays a
   type's table (`key_column`, `parent_column`, `position_column`, `owner_column`, then
   `own_fields`) and recurses through `fields`/`field`: `value_column`, `reference_column`
   (`reference_target`: stops `NotStored`, `NotWritten`), `owned` (a simple enum's column or
   `plain_list`, a child `type_table`, or a `judgement`). `judgement` takes the change's choice,
   else `TableConventions::judgement`; `inlined` wraps the value's columns with the `inline`
   template, `enum_columns` adds the tag and each variant's fields. A judged table's
   `TablePlace::table_address` is `judged_table_address(path)` (`<path>#table`, `JUDGED_TABLE`),
   while its columns and the tables below it are addressed from the path (`FieldsPlace::of_table`
   takes it apart), so a choice and the table's name never share an address;
   `TableLayout::judgement_giving` finds the point that gave a table. A `FieldsPlace` carries the
   holder table, the address and field path so far, whether the fields may be empty, the
   judgement point that inlined them and the enum variant they are in (`enum_columns` sets it;
   `inside` clears it); nothing is named twice. `FieldsPlace::spot_of` gives each field's
   `FieldSpot` (`table_layout.rs`: `inlined_by`, `variant`, `part`, the field's own `presence`),
   which a `Column` (`spot`), a `JudgementPoint` (`spot`, beside `columns_presence`, whether all
   its columns may be empty) and a `LaidTable` (`field` and `spot`, from `TablePlace::held_as`, a
   `HeldAs`; `HeldAs::root` for the root's) keep. A tag, a list's value and a column the rules add
   hold `FieldSpot::none()` (a tag keeps its `inlined_by`); a list's value column has the list's
   item type as its `core`.
2. **Apply the judgements** — `every_change_has_its_row`: a choice names a `JudgementPoint`, a
   name a table or a column (`UnknownAddress`, `BadChoice`, `NotAJudgement`).
3. **Apply the names** — `named`: `proposed_names` (kept for the form), `renamed` rows, then
   `with_links_followed`: every `TableRef::Here` (a table's `parent`, a column's `target`)
   follows its table by address. A table's parent and position columns are columns like any
   other, so `LaidTable::parent_column` and `position_column` read their names as renamed.
4. **Check the names** — `names_are_usable`: the pack's `names` form, `first_twice` for tables and for each
   table's columns, and `OtherTables::holding` for names another record keeps.
5. **Give each row its status** — `with_statuses`, from the changes and their `ChangeOrigin`.

`model_conventions.rs` reads `[tables]` into `TableConventions` (each name a `NameTemplate` checked
by `name_template` against `TABLE_TEMPLATES`, `variant` among them; `present`, optional, read
with the `presence` kind by `presence_rule` into a `PresenceRule` (both or neither;
`check_against` checks its kind too), which `Rules::presence_column` turns into the first column,
role `ColumnRole::Presence` at `<value>#presence`, of an optional struct kept inline (`inlined`),
nullable as the holder's place, its `FieldSpot` only `inlined_by`; `names_form`, the filter a
given name must be in, which `TableLayout::names_are_in_the_form` applies (`is_in_form`);
`suffix_column`, required when `column` uses `suffix`; every added kind, `owner` too, required; the rule choices `Judgement`, `OwnerOn`, `ChildKey`,
`ListOrder` by `one_of`; `AddedKinds`; `check_against` the kinds table). `table_changes.rs` holds
`TableChanges` (`read`, `of_pairs`, `from_the_record`, `over`, `written`, and `with` and
`without` for a `formEdit` rename, put back or judgement). The variants' fields an
enum with data needs come from `query_shapes.rs` (`Variant::fields`) through `aggregate.rs`
(`ModelVariant`); the model walk (`Reader::walk_owned`) follows the owned fields of a variant
too, in a second pass after the plain fields (`Reader::reach_through_variants`, over
`ModelType::variant_fields`, the walk's order of types growing as it goes), so a type a plain
field holds takes its parent, wrapping and depth from that field, and `Load::Added { weight:
Weight }` reaches `Weight`; the model screen draws a variant's owned fields too (`held_lines`
in `aggregate_text.rs`, over `ModelType::fields_and_variant_fields`),
and `Rules::enum_columns` lays its field out as any other: a judgement point at
`…load.Added.weight` whose `FieldSpot` has the variant, its columns inside it with
`inlined_by` that point. `table_layout_datum.rs` gives `datum()` and `json()` (each table's `path` up to
the root, `inlined`; a column's and a table's `FieldSpot` as `within`, `variant`, `part` and
`optional` by `spot_parts`, `within` being the inlined point's `field` (`inlined_field`); a
column's `under_variant` (`is_under_a_variant`: its own spot's variant, or any inlined point's
around it, followed up `inlined_by`); each inlined point's `address`; each
column's `core` and `refers_to`, set by `field_column`,
`reference_column` and `owner_column`, and `target_column`, from `TableLayout::target_column_of`:
the key (`LaidTable::key_column`) of the table of this layout it points at, as renamed, or the
other root's `Column::target_key`, which `root_key_of` takes from that root's record
(`OtherRecord::root_key`, `OtherTables::root_key_of`) else the `id` convention), the facts
`has_parts` (more than one table) and `has_lists` (a table with `Held::Many`), `used_kinds`, and
each table's `key` (`key_datum`: `LaidTable::key`, the column `key_column` names, as a column
record; `no_column_datum`, every part empty, when there is none), checked against
`layout_schema.rs` (`LAYOUT`, `TABLE`, `COLUMN`, whose `kind` is a `KindKey`; `TABLE.key` is a
`Record` of `COLUMN`) by `the_layout_schema_has_every_part_of_the_datum`. `table_layout_text.rs` draws
the screen (`tables_text`) and the stops (`layout_stop_text`).

### The record of an aggregate

`domain/aggregate_record.rs`: `AggregateRecord { root, feature, shape: ShapeLines, tables:
Option<ApprovedTables>, steps, shared, checks, choices }` (`shared: Option<bool>`, written by
`record_step.rs` from `Aggregate.sharing` on every write and read by a rule's
`except_written_for`; `checks` by sequence then generator; `choices` by input name, each a
`Choice { value, left_out }`, written by `choices_text` as `[choices.<input>]`; a plan carries
the earlier `checks` and `choices` through), read strictly by serde (`deny_unknown_fields` at every depth) in
`read`, and from a file by `read_file`, which also refuses changes that do not read
(`TableChanges::of_pairs`) and a `root`/`feature` its path is not named for (`misnamed_record_text`), and written by hand in a stable order by `written` (`head_text`, `shape_text`,
`tables_text`, `steps_text`). `ShapeLines::of` makes the sorted lines; `age` compares them with
the model now (`changes_to`: `Set gained rpe`, `Set.reps is now i64`, `Entry lost notes`) into a
`RecordAge`. `ApprovedTables::of(layout, changes)` is what a step approved; `changes()` gives
them back to a proposal marked `ChangeOrigin::Record`, and `other_record` what another
aggregate's proposal needs (`OtherRecord { path, root, tables }`; `OtherTables::root_table_of(root, feature)` takes the
first table of a record that has any, in the reference's feature, so a record a step without tables wrote leaves a reference to
the `table` convention). `record_path` and `RECORDS_DIR` place the file.

`ports/records.rs` (`Records`: `read(feature, root)`, `all()`) is read by
`adapters/toml_records.rs`: `TomlRecords { view, root }` reads each file through the view it
owns (a boxed `CodebaseView`, so the editor's unsaved text counts when the server gives it the
edited view) and lists the folder on disk (the view's listing leaves hidden folders out).
`Wired::records` reads the disk; the server's `records_as_edited` reads the buffers.
`InputSources::records` and `PlanDeps::records` carry it to the proposal and the plan.

## Sequences

A sequence is read in `domain/sequence.rs`: `Sequence::read(id, text, generators)` deserialises
`SequenceFile` strictly, then checks each step (`step_of`: a generator, through
`generator_takes`, or an `id` for a step done by hand, through `id_is_a_bare_key` and
`no_picks_by_hand`; neither or both is refused; then `done_of`, `check_of`), `each_key_once`
and `start_of` (the `start` generator exists and loads); every template goes through `reads_only_root_pairs`
(`pieces` for the names, then `fill` over sample values for the filters). Its types say what it
guarantees: `Sequence { id, name, summary, over: Over::Roots, input, steps, start: Option<String> }`, `Step { name,
key, generator: Option<String>, done: DoneTest { exists, holes: HolesRule, picks }, check: Option<Check> }`
(`picks_is_an_input_of` checks `done.picks` names a picks input of the step's generator).
`RootPairs::of(model)` fills a step's templates (`Step::exists_paths`, `Step::check_args`) from
`inputs::root_pairs`, the same pairs a generator's one-line templates see
(`Values::with_model` keeps `root_pairs_of`; `generator_checks::known_names` allows
`root_pair_names`: feature, file and the `ROOT_FACTS`). A problem is a `SequenceProblem { sequence, why }`, shown with its file.

`ports/sequences.rs` (`Sequences`: `all`, `named`) is read by `adapters/sequence_dir.rs`
(`SequenceDirs`), which lists `SEQUENCES_DIR` on disk and loads the project's generators once per
call to check the steps against. `Wired::sequences` carries it.

The status is worked out in `usecases/sequence_status.rs`, never kept, and nothing is written
while it is: a checklist is a question. `sequence_status(deps, sequence, root: Option<&str>,
trusted)`: (1) `aggregates_of` reads the aggregates with the `model.toml` of the first step that has a
generator (a sequence whose every step is done by hand is told so) (`choices_for::aggregates_for`, the same cache a root input uses) and
`root_in_sequence` finds the root (`first_root` when none is given: the first of
`FoundAggregates::aggregates`, path order) and builds its `RootInSequence::of`: its `RootPairs`,
its record (a record that does not read counts as none) and `generations_elsewhere` (the ids of
the generations whose root input names another aggregate: `GenerationsForRoots::read` resolves
each generation of `StatusDeps::generations` once, `elsewhere` filters them per root); (2) `open_holes::holes_still_open`
once, which looks each saved hole up again and writes nothing (`open_holes`, which only moves the open ones to their
current line under the store's lock through `HolesStore::change`, is for `spellbook holes`, the
marks and apply); (3) `step_lines` folds over the steps: `step_found` gathers a `StepFound`
(each `exists` path and whether the view has it, `holes_holding_back`: the holes in
`covered_files` plus those the step's generator left anywhere unless `generations_elsewhere`
holds their generation, so the status does not rest on the record; the step's `HolesRule`;
`picks_new`, the new items of its `done.picks` input from `pick_offer` over a `Values` holding
the root's model, as the form asks it, each a `NotYet::PickNew`; `tables_stale`, what changed
since the record's approved tables when the step's generator has a tables input and
`AggregateRecord::age` is `Stale`, a `NotYet::TablesStale`; its `CheckState`). A step done by
hand has no generator: `covered_files` adds no files from the record, `holes_of_step` counts
only the holes in its files, and it has no picks, and `StepStatus::of(before, found)`
in `domain/step_status.rs` decides `Done`, `Partial(Vec<NotYet>)`, `NotStarted` or
`Waits { on, tables_stale }`: a step that waits keeps `StepFound::tables_stale`, because a field
added to a stored root can break the build at the owned rows file and so fail the step before,
and its notes then add `waiting_tables_stale_text`; `root_status.rs::enter_of` opens the step's
form for it, not the "waits" sentence. `StepLine::shown(trusted)` turns each into the `StepShown` the reply carries
(every note's text is built there: `not_yet_text`, `waits_text`), and `Checklist` is the whole
reply, with `roots: [RootOffered { name, feature }]` for the window's root picker and
`root_label` (not serialised) for the drawing's head; `steps_text` draws it for the command
line.

A step's check state comes from `sequence_status::check_state`: the record's
`[checks.<sequence>.<key>]` (`AggregateRecord::check_of(sequence, key)`, the key being `Step::key`: the generator, or the id of a step done by hand; `CheckRun { result: CheckResult,
at, command, covers, files, each }` in `domain/aggregate_record.rs`, `ChecksBySequence` the map)
counts only when its `command` is the step's `check_args` now, and only while the fingerprint of
`covered_files` is its `covers` both through `sources.view` and on disk (`CoveredNow::as_checked`:
a buffer still holding the checked text over a disk a tool rewrote must not show ✔); no entry, or one for another
command, is `NotRun`. `domain/fingerprint_files.rs` (`Fingerprint::of`) hashes the sorted
`(path, FileRead)` pairs (`Text`, `Missing` or `Unreadable`, tagged, each text with its length
first); `covered_reads` gives them, and `Fingerprint::of_one` is the same over one file, which
`run_check` keeps per file in `each` (path to `sha256:…`; empty in a 0.11 record, and then not
written).

When `covers` no longer matches, the state is `FilesChanged(Vec<ChangedFile>)` (`domain/
step_status.rs`; `ChangedFile { path, how: HowChanged }`). `CoveredNow` reads the covered files
twice: through `sources.view` and through `StatusDeps::on_disk`, the disk, which is what the
check's command ran over (`Wired::status_deps` sets it to `Wired::view`; on the command line
both are the disk, in the editor `sources.view` is `Server::view_as_edited`, the buffers and
landing texts over the disk). `CoveredNow::changed_since` concatenates `differing_from_each`
(a file whose view or disk text does not give its `each` fingerprint: `OnlyInTheOpenBuffer` when
only the view differs, `OnDiskNotReloaded` when only the disk does, else `OnDisk`),
`new_since_the_check` (covered now, not in `each`: `NewSinceTheCheck`) and `no_longer_covered`
(in `each`, not covered now: `NoLongerCovered`). For a record without `each`, when the disk
still gives `covers` the files whose view text differs from the disk's are
`OnlyInTheOpenBuffer`, and when the view does they are `OnDiskNotReloaded`; otherwise (or when
no single file can be named) every covered file is `Unknown`. `files_changed_text` writes the note, naming the
files as conjure does (`names_told_apart`, copied: spellbook cannot depend on conjure), or
`files changed since the check (run the check again to see which)` when all are `Unknown`.

The editor's check (`Server::checked`) reads the covered files from the disk
(`Wired::input_sources`), as the command does, so the fingerprint it keeps is the disk's. A
buffer that differs from the disk therefore keeps the step partial however often the check
runs again; the note says it is only the buffer, which is what the trial's stale check was.
The other way round (the disk rewritten under a buffer not reloaded) is partial too, in the
editor and on the command line alike.

`usecases/run_check.rs` runs one: `run_check(deps, sequence, root, number)` (1) finds the root,
checks that its record reads (`record_reads`: a broken record is `CheckStop::Record`, and
nothing is written), the step and its `StepCheck` (`check_of`), (2) `ready_to_check` (every
`exists` file there, nothing from `holes_holding_back`, else `CheckStop::Waits`), (3) reads the
covered files (`covered_reads`), calls `ports/check_runner.rs`'s `CheckRunner::run(args, dir,
timeout) -> CheckRan { result, output_tail }`, reads them again and stops with
`CheckStop::FilesChanged` when they differ (`files_unchanged`), and (4) `keep_in_record` reads
the record again at the end, puts the run in (`AggregateRecord::with_check`, or
`AggregateRecord::new_for` when there is none) and writes it through the `Workspace` port
(`write_changed` over the very text just read, or `write_new`), reading and writing again up to
`RECORD_TRIES` times when another writer got in between (`write_record_once`, `KeepStop`).
`adapters/process_check_runner.rs` (`ProcessCheckRunner { running: RunningChecks }`,
`Wired::check_runner`) starts the command with `sorcerer_core::adapters::platform::process::start`
(its own process group or job object), reads both pipes on threads into the last 40 lines
(`LastLines`), lists the `Running` in its `RunningChecks`, polls `try_wait` (`wait_or_stop`,
`Ended::{Exited, TimedOut, Lost}`), at the timeout `Running::stop`s the whole group, and always
`Running::stop_group`s once it ended, so a program the check left behind does not keep running
(on Unix a group id is not reused while one of its programs is left; on Windows the job is
ended). `RunningChecks::stop_all` stops every check still running; the server calls it from
`Product::shutdown`. `Wired::status_deps` and `Wired::check_deps` put the dependencies together
over one request's `InputSources`; the holes are looked up in `sources.view`, the same view as
everything else (in the editor, its buffers).

`record_step::record_file` builds the record a step writes: it keeps the earlier `checks` and
`choices` and sets `shared` from the model. Trust stays in sorcerer-core's `needs_trust` for the server as
a whole; a sequence's checks are spellbook's own reasons, `adapters/sequence_dir.rs`'s
`sequence_trust_reasons` (read loosely, so a broken sequence still lists its commands, via
`checks_declared`). It returns `CheckToTrust` values (file, step number, step name, command), which
`cli/trust.rs`'s `checks_text` prints grouped by file with each template part as `<name>`, and
`cli/doctor.rs`'s `trust_row` reads. The trust document names each check by `DeclaredCheck`'s
`key`.
`spellbook trust` calls `trust_checks`, which keeps `checks_digest` (a SHA-256 over the trust
document, below) beside the root through core's `TrustList::trust_commands`
(`trusted-commands.toml`, a file of its own so `trusted.toml` stays readable by older versions);
`checks_trusted` is `Yes` only while `TrustList::commands_trusted` finds the same digest, so a
changed command asks for trust again.

### The status

`usecases/root_status.rs` answers `spellbook.status` and `spellbook status` (`cli/status.rs`).
`root_status(deps, sequences, asked: StatusAsked { root, file }, trusted)` reads as its steps:
`LoadedFlows::of` keeps the sequences that load (the first problem becomes `problem`) and
`start_offered` the first `start`; `aggregates_of` finds the roots (with none, or no sequence,
`nothing_to_show` answers `root = null` and the reason as `headline`); `holes_still_open` once;
`every_root` works out each root in each flow once (`RootWorkedOut::of`: `RootInSequence::of`,
then `step_lines`, public in `sequence_status.rs`) into a `RootWorkedOut { named, aggregate,
in_flows, last_worked_on }`. The names come from `FoundAggregates::menu_values` (one pass,
the same rule as `choices`) and each flow's generations from `GenerationsForRoots::read`, once
per request, so the work grows with the number of roots, not faster. `last_worked_on` parses
the record's `[steps.*].at` and `[checks.*.*].at` as times. `root_shown` picks the root asked
for by name, else among the roots whose `covered_files` hold the file
(`RootWorkedOut::covers`) the one worked on last (else the first), else the latest worked on,
else the first not done, else the first. `RootInFlow::shown` builds each `StepWithHoles` from
`StepLine::shown_with(trusted, HoleNotes::ListedApart)` (the hole-count notes left out),
`holes_of_step` (each placed by `hole_shown` through `open_hole_places::placeholder_span`, its
columns in characters; holes sharing a placeholder on one line take its matches in turn,
`nth_placeholder_span`) and `enter_of`. `roots_summarised` sorts by `ListedOrder` (group, latest
first, model order) and summarises each with `RootProgress` (over the `StepLine`s: `mark`,
`progress_text`, `headline_text`, `all_done`, the one rule for a root being done). The sentences
(`done_step_text`, `waits_step_text`, `hole_text`, the done headline, `problem_text`) live in
`domain/step_status.rs`, which also draws the lines (`status_text`, with the problem under the
head; `spellbook status` then exits 1). Every root is worked out on each request: on sisyphus
(two roots, one sequence of four steps) `spellbook status --json` takes about 0.2 s, the whole
program included; the status itself takes about 0.33 s at 300 roots and 0.66 s at 600 (release
build, `a_project_of_hundreds_of_roots_is_answered_quickly`).

### The next step

`domain/next_step.rs` is the wording and the type. `NextStep { text, action: Enter }` serialises as
`{ text, do }` and is `RootStatus.next` (`domain/step_status.rs`, null when the root has no
step). `NextWhy` says why the first step not done is not done (`NotStarted`, `Missing(path)`,
`TablesStale`, `HolesOpen(n)`, `PickNew(name)`, `RunCheck`, `CheckFailed`, `NotTrusted`), `NextPlace`
says where it is (flow, step, its number, the flow's steps, how many are done), and `next_text`
turns the two into the sentence. `all_done_next_text`, `checking_text` and
`checks_not_trusted_text` are the other three sentences. No wording lives in the use case.

`usecases/root_status.rs` chooses. `next_of` takes the flows of the root shown: with a step not
done, `RootProgress::first_not_done` gives the step, `why_of` its reason (the first
reason the step's status lists: a missing file, stale tables, open holes (counted over every
holes reason), a new pick or the check, which is `NotTrusted` when the project is not trusted)
and `place_of` its place; `enter_of`, or `first_hole_of` for open holes, or `check_of` for a check,
gives the `Enter` that becomes `next.do`; with every step done, `all_done_next` says done and `Enter::Status` shows the
status. `Enter` has three variants that appear only in `next.do`, never on a step row, so an
older status buffer never meets them: `Hole`, `Check` and `Status`. The reply is for the root
shown only (`RootStatus`), not for each `RootSummary`.

The lens and `spellbook.next` are in `adapters/lsp/lenses.rs` and `steps.rs` (see "The
server"). The fallback in `Server::next` is where the trust gate sits: a check goes through
`Server::check`, which refuses an untrusted project, and the untrusted `next.do` is only a
sentence (`checks_not_trusted_text`), so a click in an untrusted project starts no process.

`usecases/sequence_places.rs` says where a generator stands, for the person who is about to
run it: `in_sequence_text` (`starts Aggregate (4 steps)` or `Aggregate step 2`, the first
sequence in file order that names it; `list_generators` puts it on `GeneratorSummary.in_sequence`
and `cli/list.rs` prints it after the id), `start_note_text` (the first note of a start's plan,
added by `with_start_note` in the LSP's `planned_generation` and in `cli/new.rs`) and
`begun_after_apply` (after the apply, the first written file that `root_in_file` reads as a root
gives `begun_text`: `Workout starts Aggregate (4 steps). Next: Domain model.`; `Server::say_begun`
shows it as an information message, `cli/new.rs` prints it unless `--json`). A fix, and a start
whose files do not read as a root, say nothing. `steps_text` writes `1 step`, `3 steps`.
`loaded_sequences` keeps the sequences that load and `as_refs` hands them over as the slice
these functions take.

### The window in VS Code

The Generate window is a webview panel, in `editors/vscode/sorcerer/src/spellbook/`:

- `generateModel.ts` (pure, node's test runner covers it) holds the whole state, `GenerateState`,
  and every decision. `callFor(state, event, here)` is what one page event asks
  (`openOn` for a pick: `spellbook.form [generator, inputs, here]`; an edit:
  `spellbook.formEdit [generator, given, here, edit]` with the `given` of the last
  reply passed through unread (`edit` is one of the nine shapes of `generateEdits.ts`: a text, a
  row's part or flag, a row added or removed, a tick box, a rename, a name put back, a
  judgement; `serverEditOf` turns the page's `text` of a rename or judgement into the server's
  `name` or `value`); Apply: `spellbook.apply [plan id]`, with `{ open_first_hole: false
  }` from the status view). `planCall` asks `spellbook.plan [generator, plan_inputs]`, nothing
  else. Every call takes the next `generation`, and `afterReply(state, generation, reply)` keeps
  a reply only when it answers the newest call: an older one (a plan an edit has overtaken, a
  form of a generator no longer picked) leaves the state as it was. Because `given` is what the
  server built from every edit so far, two edits are never out together: one made while a form
  reply is out waits in `unsent` (`waitingWith`: a later text of the same input replaces a
  waiting one, any other edit only the last waiting one when both set the same cell, box, name
  or judgement, and the order is kept). An edit that shifts a table's rows (a row added or removed,
  a name put back) locks its input (`locked`, `lockedBy`) from the moment it is taken until a form
  is drawn: the input is drawn in a disabled `<fieldset>`, and any other edit of it is dropped
  (`isRefusedWhileLocked`), so a double click on Remove sends one edit and no edit carries a row
  number the server no longer has. The whole control is inert while locked, so a rename or a
  judgement typed in the same window is lost too (it lasts one round trip, and nothing is applied
  to a wrong name). A text edit locks the tick boxes the same way (their items follow the root),
  and each list the person has not edited yet (its rows come from the root's record). A cell or tick edit made before the shifting one stays queued ahead of it
  with the numbers of the form shown. When the server refuses an edit (a stop), `refused` draws
  the last good form (`latest`, the last reply taken even when it was not drawn), shows the
  sentence and keeps the edits waiting behind it, sent with the `given` of that reply; it locks
  again what those waiting edits lock, so an input with a Remove still waiting stays inert. When the
  reply comes its `given` is taken, its form is not drawn (the person has typed since), and
  `nextCall` sends the waiting edit with that `given`. An Apply before the plan of the form shown
  waits (`applyWanted`) and an edit drops it; a form that stopped applies nothing, and `planFor`
  is set only when a plan reply is taken, so an overtaken plan never counts as the form's. Apply
  on a plan that stopped (a plan's stop, or an apply's: the server keeps a plan ten minutes and
  hands it out once) applies nothing and forgets the plan and `planFor`, so the plan is due again;
  the panel's `handle` then asks it at once (`askPlanIfDue`), and the page's **Make the plan
  again** is a `data-apply` button. The new plan is drawn, never applied by that Apply. An Apply
  that waited for a plan which then stops is dropped in `nextCall`, and the stop stays drawn. While an
  apply is out only the filter and the focus are taken. `viewModel(state)` is what the page draws
  (`follows <uses>` while an input is not in `edited`, the menu's `(none)` and `new…`, a root's
  `read.lines`, `Problem: …` or the help, the plan worded by `fileItems` in `plan.ts`), and
  `pageEventOf` is the only door for the page's messages: any shape but the ten events is
  dropped, and an `edit` is checked by `pageEditOf` against the shapes of `generateEdits.ts`. `windowOrPrompts(commands, setting)` chooses the window when the handshake's
  `executeCommandProvider.commands` holds `spellbook.formEdit` and `sorcerer.spellbook.window`
  is on.
- `generatePage.ts` (pure) turns the view model into HTML: `pageHtml` the page with its content
  security policy (`default-src 'none'`, the media folder's stylesheet, the one script by its
  nonce), `formHtml` what `<main>` holds, posted after each change. Every text is escaped. Each
  control carries `data-edit`, the JSON of its edit without the value, and `data-input`, the
  input it shows; the script posts `data-edit` with `text` filled from a text box or a menu and
  `on` from a tick box, and a button's `data-edit` as it is. The three controls beyond a box are
  drawn by `rowsHtml` (a `<table>`, a cell that does not apply an empty `<td tabindex="-1">`, a
  `<datalist>` for a part's `suggest`), `picksHtml` and `tablesHtml` (a text box for each table
  and column name, **put back** only where the status is `renamed` or `from the record`, a menu for
  each judgement), from the view parts `generateControls.ts` makes of the server's `parts`,
  `flags`, `items`, `record` and `tables` (`rowsView`, `picksView`, `tablesView`; a pick is
  ticked when a name of the comma text has the same words as its name, `wordsOf`, as the server's
  `same_name`). The focus is kept to the cell (`focusCell`, the control's `data-key`; the script's `patch` does not keep the text of a control
  drawn disabled, since the edits typed in it were refused), so a panel
  shown again puts it back in the cell it was in. Their unit
  tests read the replies kept under `test/fixtures/spellbook_rows/`, `spellbook_picks/` and
  `spellbook_tables/` (captured from the 4a server; the tables are sorcerer.nvim's seven).
- `media/generate.js` only wires DOM events to messages and patches the form it is sent into
  the page in place (`patch`): children are matched by key, not by place (`partKey`: the page's
  `data-key` on an input's row, a row's cells and tick boxes, the stop and help lines, a planned
  file and a generator, else the field's input), and a node of the same kind, and for a field the same input, is kept,
  so the control a person is using is never replaced (a menu stays open, a composition goes on),
  and the focused field keeps the person's text and caret (the reply may answer an earlier
  keystroke); a tick box takes the server's state even while it is in use. A menu's options are
  matched by place, so they can move under it (`choose…` goes once a required menu is filled):
  a menu in use keeps the value it holds, read before its options are patched, while that value
  is still offered, and any other menu is set to the server's value (no option's `selected` is
  patched). A focus the script gives itself (on load, or when a menu became a text box) is not
  posted (`focusQuietly`); with `callFor` giving the same state back for a focus already held, and
  the panel posting only a form that differs from the last, a draw never asks for another. It posts `{ close: true }` on `Esc`, unless an input method is composing (`isComposing`: its
  `Esc` cancels the composition); `ctrl+s` is the
  workbench's binding of `sorcerer.generate.apply` (`when: activeWebviewPanelId ==
  'sorcerer.generate'`). Its test runs it in jsdom (`test/unit/spellbook/generateScript.test.ts`).
- `generatePanel.ts` (`GenerateWindow`, one window at a time) opens the panel with no
  `retainContextWhenHidden`: when it is shown again (`onDidChangeViewState`) the page is drawn
  anew from the state. It sends the model's calls to the folder's client (`serverOf`), asks the
  plan 250 ms after a form is drawn (a `Latest` ticket from `src/shared/latest.ts`), shows a
  planned file beside it (`PlanPreviews.showOneFile`; after each reply, `forgetOlderPreviews`
  closes the tabs of the plans `plansNoLongerShown` names, so a tab never shows an older plan's
  text), keeps the recent generators in the
  workspaceState key `sorcerer.spellbook.recentGenerators` (`recentGenerators.ts`, no cap), and
  ends with the apply's reply. A panel closed while the apply is out (`onPanelClosed` in the
  model says `end with the apply`) does not end the window: `panelClosed` keeps that answer (`closedDuringApply`),
  nothing more is drawn, and `send` still takes the apply's reply, so `run` answers it and `finish`,
  the status, the recents and the refused-file warning follow; an apply that stopped is said
  (`endedWithoutItsPanel`), as there is no page to show it on. A form edit the server refuses as a command it does not have (an
  older spellbook answers InvalidParams, `no command spellbook.formEdit`), or answers with neither
  a form nor a stop, hands the window to the prompts (a spellbook older than
  `formEdit`, should the handshake be wrong); any other failure is shown as the form's stop, and
  the form stays.
- `newCommand.ts` (`generateIn`) is the one door: `spellbook.new` and the status view's Enter and
  `n` go through it; a fix and a sync keep `flowIn`'s prompts. The test hook is
  `api.spellbook.generate: { post(event), viewModel(), html(), settled(), reveal() }`; the e2e cases are
  in `test/e2e/spellbook.test.ts` and `status.test.ts`; `the_table_adds_a_row_ticks_a_flag_and_applies` adds a row to the `table`
  generator's list (files under `test/fixtures/list-project/`, copied into the spellbook suite's
  workspace by `makeBistro`) and applies.

### The status in VS Code

The view is `editors/vscode/sorcerer/src/spellbook/statusTree.ts` (pure, covered by node's test
runner), `statusView.ts` (the tree and when it asks) and `statusActions.ts` (what each key does),
with `Latest` in `src/shared/latest.ts`.

`statusTree(reply, checking, outputs)` turns a `StatusReply` (typed after `RootStatus`, with
the fixtures under `test/fixtures/status/`, sorcerer.nvim's, extended with `next`, `end_column`
and a second sequence) into `StatusNode` rows: `sentenceRow` (the problem, or for a project with
no root the headline), then one `stepRow` per step (a `flowRow` above them only when there are
several sequences), each with `holeRow`s, a dimmed row per note and `failedCheckRow` (the lines of
the failed check, kept by `stepKey` = `root/sequence/number`, folded). A row's `id` is made from
the step's key, number and name, so VS Code keeps the selection and the folding across a redraw.
`enter` is the server's own and is sent back unread. `statusHeading` is the view's title and
description, `rootChoices` the `s` pick (`feature::Name` when two roots share a name) and
`checksTo` the steps `r` checks (each earlier stale step, then the target).

`StatusPane` (`statusView.ts`) is the `TreeDataProvider`. `ask` sends `spellbook.status
[root, file]` straight to the folder's client (`serverOf` in `newCommand.ts`: the id
`spellbook.check` is the extension's own, so the server's must not go through VS Code's command
registry) and draws the answer only when its `Latest` ticket is still the newest; a `{ stop }`
reply is shown as a warning. It asks again on `showHere` (`ctrl+m m`), `refreshNow` (`Shift+R`,
and when the view becomes visible), `askSoon` (300 ms after a save in the folder while the view
is visible, and after `spellbook.new` applies, through the `afterApply` argument of
`registerNew`), and after each check (`runChecks`, one step at a time, stopping at the first that
does not pass: `didNotPass`). `statusActions.ts` has `enterRow` (`form` runs `StatusPane.generate` with
`openFirstHole: false`, which the window or the flow sends as `spellbook.apply [id, { open_first_hole: false
}]`, through `StatusPane.generate`, which is `generateIn`: the generator window when it can,
see "The window in VS Code"; once it ends, applied or not, `generate` and `newRoot` focus the
view again (`sorcerer.spellbookStatus.focus`: closing the window gives the focus to the editor
behind it); `file` opens; `say` is a 4 s status bar message; a hole row opens its
file with the placeholder selected), `runCheckOf`, `switchRoot` and `newRoot` (the start's
generator, the same way).
`runEnter` is the same dispatcher for anything the server says to do (`Enter` in `statusTree.ts`,
now also `hole`, `check` and `status`, which only come in `next.do`); a form from a code origin
(`{ by: 'code' }`) runs `StatusPane.generate` too, without `openFirstHole: false` (`generateFromCode`,
ending in `finish`), and `runEnter` gives back the apply's reply. `Askers` in `newCommand.ts` is
the Asker of both this view and `spellbook.new`, so a test answers for both. The test hook is
`api.spellbook.status: { rows(), asksSent(), ready() }`; its e2e suite is `test/e2e/status.test.ts`, on the
project in `test/fixtures/status-project/`.

#### The next step in VS Code

`nextCommand.ts` (`registerNext`) registers the extension's own `spellbook.next [root?, what?]`
(the lens, the key `ctrl+m b n`) and `spellbook.open [generator, given]` (the lightbulb's form
actions); both ids are in `OWN_COMMANDS` of `start.ts`, so the language client does not register the
server's. `nextHere` checks that the server lists `spellbook.next` (`nextSupportOf` in `next.ts`:
a client whose handshake has not ended is `starting` and says to try again in a moment; an
older server is told it needs 0.17), asks `spellbook.status` again (the root given, else the file in hand's) and gives
`status.next.do` to `runEnter` (a form goes through `StatusPane.generate`, so the generator window opens when the server has `spellbook.formEdit`, else the prompts); `what == "status"` calls `StatusPane.showRoot`. A `form` that
`pendingOf` (`next.ts`, pure) finds as a step's own `enter` is remembered by `RememberedChecks` (per
folder and root). `RememberedChecks.looked`, on the apply and on a save of one of the step's hole files
with none of them unsaved (`saveSettlesStep` in `next.ts`; a save elsewhere asks nothing), asks
the status and gives it to `afterApplyFromCode`: `next.do` is that step's check, run it once and
forget; `next.do` is a hole listed under that step, keep; anything else, forget. A stop on a save is
silent. The entry is deleted before the check runs, so two saves at once run it once. The lens and
the lightbulb are the server's; the plan's `notes` are the top rows (separators) of
`PlanPreviews`' pick (`planNotes` in `plan.ts`), and `generatorDescription` (`inputs.ts`) puts
`in_sequence` in the generator pick. Tests: `test/unit/spellbook/next.test.ts` and the `next`
describe of `test/e2e/status.test.ts` (it adds a check to step 1 of the fixture and trusts the
project again).

### The status in Neovim

sorcerer.nvim's `lua/sorcerer/spellbook_status.lua` draws the same reply into one scratch buffer,
`spellbook://status`. `M.open(client, o)` shows it (`M.command` is `:Spellbook status` and the
key): `buffer_of` makes or reuses the state, `show_window` opens it where the `spellbook.status`
setting says, and `ask_status` sends `spellbook.status` and drops an answer a later ask has
overtaken (the same rule as `Latest`). `layout_of` builds the lines (`header_text`,
`add_step`, `key_line_text`) with a `rows` table saying what each line is, and `draw` keeps the
cursor on the same step by number and name (`whereabouts`, `row_for`). Keys are bound in
`bind_keys`: `enter_here` (`enter_step` opens the form through `spellbook.open_step`, or a
file, or says; `open_hole` opens the hole and starts a hole session), `check_here` (with
`checks_to`, `is_stale`, `run_checks`, `did_not_pass`, `keep_answer`), `switch_root`, `new_root`
and `M.redraw`. A save redraws after `debounce_ms` (`redraw_soon`, `saved_a_file`), entering the
window redraws (`entered_a_window`), and `M.after_apply` is told by `spellbook.lua`'s `apply`
when an apply started from the window ends (`settle` puts the cursor on the step or its first
hole and checks a step that left no hole).

`lua/sorcerer/spellbook_next.lua` handles the server's `spellbook.next [root, what?]` (the code lens, the first code action, `<leader>mbn`): `run` asks `spellbook.status` again and does `next.do`: a form with only the root given, a file, a hole at its character column turned into a byte column, a check, a sentence or the status. A form opened from code that leaves holes is remembered per client and root (`after_apply`); on a save in its project (`saved`) the step's check runs once when `next.do` is that check, the entry stays while `next.do` is one of that step's own holes, and anything else forgets it. On Neovim 0.12 the lenses are on through `vim.lsp.codelens.enable`; on 0.10 and 0.11 they are refreshed on `BufEnter`, `BufWritePost` and `InsertLeave`.

### Tick boxes in the editors

What a tick sends is decided by the server: an editor sends `spellbook.formEdit`'s `{ input,
pick, on }` and draws the reply (see "The edits of `formEdit`" under "The server"). VS Code's
generator window draws a picks input as its comma text in a text box for now, sent as `{ input,
text }`. Until sorcerer.nvim moves onto `formEdit`, it joins the ticks itself,
as below.

The form's `Control::Picks` (see "The server") is drawn by sorcerer.nvim's
`lua/sorcerer/spellbook_form.lua` and `spellbook_window.lua`: one line per item, first on the
label's line, `[x]` ticked, `[ ]` not, and a dimmed `[-]` for a made item, with the state word
(`new`, `left out`, `made`) after it. Every item that is not made is a stop of its own
(`what = "pick"`, `item` its index), so Tab, Shift-Tab, `j` and `k` skip made ones. Space, Enter
and `x` (on a pick only) call `M.toggle_pick`, which sends the ticked names in the model's order,
comma-joined; with every box unticked it sends `""`, which the server reads as ticking nothing
(`PickOffer::picked`). Names are compared without case, spaces, `_` or `-`. A `note` in the reply
(`from the record`) is drawn after the input's first line and hidden once the person gives a
value. An input the server leaves out (`asked_when`) is absent from the reply's `inputs`, so it is
neither drawn nor planned. The path without the window (`ask_inputs` in `spellbook.lua`, through
`spellbook.choices`) has no picks prompt: a picks input there is given as `name=a,b`. The tests
are in `tests/spellbook_window_spec.lua`.

## Tests

Everything that decides lives in core (`domain/project_tests/`, `adapters/project_tests.rs`;
see [The core](core.md#a-projects-tests)); spellbook is how a person reaches it.

**On the command line.** `cli/run_tests.rs` (`spellbook test`): `run_cli.rs::tests_asked` makes
the arguments a core `TestsAsked` (`Here { file, line }`, `File`, `All`, `Last`, `Failed`), and
`test_output` picks `TestOutput::{Lines { colour }, Json, Quickfix}` (`Colour::for_stdout`: a
terminal and no `NO_COLOR`). `test` asks `ProjectTests::plan_asked` (a refusal is its sentence
and exit 2), prints `running_view`, runs through `ProcessTestRunner` with each `RunEvent::Line`
printed as `output_line`, then `results_view(run, ViewFor::Terminal, …)` (no keys line and no
whole output: it was printed as it came), coloured by `coloured`/`ansi_of` (the spans are UTF-16
code units, counted char by char). `stop_on_ctrl_c` installs one `ctrlc` handler a process that
raises the current run's `StopFlag`: the run's process group does not get the terminal's ctrl-c.
`exit_code`: 0 passed or none ran, 1 failed, stopped or timed out, 2 broken. `quickfix_lines`
writes `path:line:1: label: message` a failure with a place. `cli/tests_for.rs` prints
`ProjectTests::jump`'s places, `{ places, missing }` with `--json`. `cli/doctor.rs::tests_row`
describes each language with a `[test]` or a `tests.scm` (`language_tests_text`: the runner's
program and `Env::which`, `test_patterns_in` counts `@test` captures, the table's origin).

**Trust.** `adapters/sequence_dir.rs::test_setting_trust_reasons(project)` lists every key of
each project-layer `[test]` (and project-layer `[imports]`) of the loaded `Project`
(`test_settings_declared`, `settings_of`, nested tables as dotted keys), and `checks_digest(project)`
hashes them with the sequences' checks; `checks_trusted` and `trust_checks` take the `Project`, so
the server's answer is about the very value its command is built from (no second read of the disk).
The digest is one SHA-256 over one JSON document
(`trust_document`: `{"version": 2, "checks": [[key, [arguments…]], …], "test": [[key,
[arguments…]], …]}`), so no argument can read as the next key and two different sets of
commands never hash alike. The digest before 0.16.1 (length-prefixed words, in which a check's
argument could read as the next check's key) matches nothing now, so a project trusted then is
asked once to run `spellbook trust` again.
`cli/trust.rs::test_commands_text` lists them, each value through `shown_command` (an argument
with a space outside a `{= … =}` slot, a quote, or any character that is not printable ASCII or a
letter or digit, quoted);
`doctor`'s `trust_row` counts them as checks.

**In the server.** `adapters/lsp/test_runs.rs`. `Server::test` (`spellbook.test [{ uri,
position?, scope }]`) refuses unless `checks_trusted` is `Yes`, makes the `TestsAsked`
(`tests_asked`, the line from 0 made from 1), plans it, marks the covered files whose editor text
differs from the disk (`with_unsaved`, through `Client::text_of`), makes it the run going
(`TestRuns::start` raises the flag of the one before), answers `{ run, title }` and runs it on a
thread (`run_tests`): `sorcerer/testRun` `{ run, started, lines }`, one `{ run, append }` a line
heard, `{ run, ended, lines }` (`view_json` turns each target into `{ uri, line }` from 0), a
`work_done` progress line counting results, then `show_failures` and, for an editor that does not
handle the notification, a `say`. `TestRuns` holds the run going (`going`, its id and `StopFlag`)
and the failures shown (`failures`, by editor path: `FailureMark { diagnostic, test, fingerprint
}`); `Server::publish_at` adds `diagnostics_in(path)` to every file's list, so the failures ride
along with the marks and findings (a publish replaces a file's whole set). `failure_marks` puts a
failure on its test's line (the expected test whose id is the reported name), with its failure's
own place as related information when that differs; a run removes the marks of every file it
covered before adding its own (a run of every test, `RunRequest::All`, every file holding a
mark), and republishes them; a run that did not end `Passed` or `Failed` changes nothing.
`FailureMark::of` builds one mark. `forget_changed_failures` (from
`Server::saved`) keeps a mark only while its test's text has the same fingerprint.
VS Code draws every line of the view, the keys line too (`testView.ts` `documentText`), and binds
its letters in the results document (see [Editor keys](lsp.md#editor-keys)).
`test_stop`, `test_results` (the last run's `results_view` again) and `tests_for`
(`spellbook.testsFor [{ uri, position?, editorPicks? }]`: one place is shown with
`show_document`; several open the first unless the editor picks; a missing file is said unless the
editor opens it) answer at once. `code_actions.rs::test_actions` offers `spellbook: Test here`,
`spellbook: Test this file` and `spellbook: Go to tests` (`Go to the code` when `role_of` says the
file is a test file) on any line of a paired file while `checks_trusted` is `Yes`, from the tables alone.
`Product::shutdown` stops the run going and waits until its programs are gone
(`TestRuns::stop_and_wait`: the run's thread drops its end of `RunGoing::gone` once the runner
has stopped the group). A green run of every test clears the marks of its own language's files
only (`is_of_language`). The command line's `ctrlc` handler has the `termination` feature, so a
termination signal or a closed terminal stops the run too.

## Why a grammars port

`scripts/layers` refuses `sorcerer_core::adapters` in `usecases/`, and loading a grammar
(`Languages::load`) is core adapter work (it downloads or builds into the cache). So the use
cases ask `Grammars::for_path`, and `CachedGrammars` answers it. `Loaded` is a core domain type,
so the port may return it.

## The tests

The tests live in `crates/spellbook/tests/`, because they name languages
(`scripts/no-language-names`). Unit tests sit in each `domain` file. `support/bistro_fixtures.rs`
copies conjure's Python corpus base (`corpus/conjure/bistro/base`) and installs the corpus's own
`command` generator (`corpus/spellbook/bistro/spellbook/generators/command`, read with `include_str!`,
so the corpus is the one source of truth); `support/project_fixtures.rs` points the grammars at their
test sources (core's `tests/support/test_grammars.rs`, included by path: vendored or fetched by
`scripts/test-grammars`), as conjure's tests do, so no test touches the network.
`support/corpus_cases.rs` holds the corpus case runners (`run_new_cases`, `run_check_cases`,
`run_fix_cases`, `run_sync_cases`, `run_adopt_cases`, `run_load_cases`, each given a corpus folder):
`corpus.rs` runs them over `corpus/spellbook/<name>/`, and `languages.rs` over every
`corpus/languages/<name>/` (check cases; new cases where the language has `[holes]`, and a hole of
every kind left by its new and fix cases; sync cases where it has `comment`; fix cases).
`run_tests.rs` drives `spellbook test` and `tests-for` over `support/tests_fixtures.rs`, a Rust
project whose `[test]` commands are a script standing in for a runner (it prints what a runner
prints, so no real runner runs); `lsp.rs`'s last tests drive the same project through the
server (trust, the notifications, the failure's diagnostic, the jump, the code actions).
`rules.rs` covers the corpora's rules (path patterns on real paths, queries the grammars accept) and
the loader; `check.rs` the use cases on a copy of each base (a planted break, the allows, the report); `lsp.rs` drives the server over an in-memory connection with a small editor (the handshake, the
five commands, the marks on open, save and close, trust); `generators.rs` covers `[holes]` and the
loader's sentences; `plan.rs` inputs, rendering and planning; `apply.rs` writing, the records and the
open holes (a link out of the project made with core's `link_to`); `cli.rs` each command through
`main_with` with a wiring that uses the vendored grammars and a fixed clock (the fix session of the
design end to end, `the_fix_session_of_the_design_runs_end_to_end`); `anchors.rs` each phrase over
command-shaped files (one-line and one-per-line lists, a call narrowed with `in`); `fix.rs`
`fixes_for` and `plan_fix` + `apply_plan` with `use-port` (on the import, on a `sqlite3.connect`
statement with its hole, and a second run that has nothing to do). `use_corpus_rules` copies the
corpus's generators with its rules, since the rules' fixes name them. `cli.rs` also runs the
`starter` corpus's `app` (the font's bytes, the binary row, the chain's notes once each, a
`--set timestamp` naming the used migration, `plan.notes` in `--json`) and `init --pack` on a local
repository made with `git` in a temporary folder (a tag, the project's own file kept, `state/` left
out, the default branch named by its folder, a project with a spellbook refused, a revision git
lacks); `init_update.rs` runs `init --update` against a local pack repository tagged `v1` and
`v2` (untouched files replaced and the commit recorded, new generators and sequences added, edited
files kept with the pack's copy under `pack-new/`, removals with and without an edit, records and
`state/` left alone, no record, `--pack` at the recorded commit, an unmerged `pack-new/` copy kept
and named by the next update and a taken one cleared, a copy holding a merge under way stopping
an update that changes its file again, CRLF copies counted as untouched and written back in CRLF,
a link in the project refused before anything is written, a folder the pack turned into a file,
a revision that reads as an option refused, a setting that runs code said after the update, and
no empty folder left by a dropped generator); `generators.rs` the `copy` and
`[notes]` sentences and `{{ name }}`.

`adoption.rs` covers the baseline, `check --since` (in a fresh git repository) and `[spellbook.rules]`
through `main_with`; the corpus's `adopt` cases (`corpus/spellbook/README.md`) run the same on bistro
and bistro-rs. `regions.rs` covers `plan_sync`, `region_findings` and a `new` refreshing a region on bistro-rs;
`sync.rs` the `sync` command, `check`'s region findings and fix, `new`'s region row and notes, the exit
codes and `doctor`'s row, through `main_with`. `lsp.rs`'s region tests run on bistro-rs with the
corpus's `base/` laid over it (`support::bistro_rs_with_regions`): a save that writes a closed region
file and says so, one that lands in an open file as an edit (and no second edit on the next save), a
refused edit (said, the finding back), `sync_on_save = false` (the finding, said once), the two quick
fixes, and `spellbook.plan ["sync", …]` (refresh with region rows and hunks, `mode = init`, nothing to
do, a generator's plan naming its region). The VS Code e2e's last case saves hand-written commands in
bistro with the corpus's `__init__.py` markers in place: closed, the file is synced on disk; open, the
buffer gets the edit and stays unsaved. The run drops `JEV_API_KEY`, `ANTHROPIC_API_KEY` and `OPENAI_API_KEY` from its own environment and passes `--force-disable-user-env`: without it VS Code on macOS and Linux takes the login shell's environment, and a key exported in a shell profile would reach the server.

`corpus.rs` runs the corpora in `corpus/spellbook/<name>/` (`bistro` Python, `bistro-rs` Rust, and
`starter`, which has no `base` in its `corpus.toml`: an empty project, where `app` writes a manifest,
a main, a copied script and a binary font and plans the first migration by `[[uses]]`; a `new` case
compares a written file byte for byte when it is not UTF-8, `assert_same_file`);
`corpus.toml`'s `overlay` (the corpus's `base/`, the files that carry region markers) is laid over the
shared base for every case unless the case says `base = "shared"` (`project_of(dir, corpus, Base)`);
`cases/sync/<id>.{toml,patch}` runs the command line through `main_with` (`mode` for `sync`, or a whole
`command`) and compares what it printed with `expected/sync/<id>.txt`, its exit code with `exit`, and
every file it changed with `expected/sync/<id>/` (`texts_of` before and after); a load case with
`sync = true` is a mistake in `regions.toml`, its sentence the sync's stop; a `new` case compares the
files it changed (a region's) as well as those it wrote; each also has `cases/check/<id>.{toml,patch}` (a planted break, every file checked, `expected/check/<id>.json` the findings) and a `rules.toml` among its `spellbook/` files. A
corpus is a base copied from another corpus plus a `spellbook/` folder that becomes
`.sorcerer/spellbook/`; its cases are `cases/new/<id>.toml` (a generator and inputs; every written
file is compared with `expected/new/<id>/<path>` after `\r\n` becomes `\n`, and the open holes, one a
place, with the case's `[[holes]]`), `cases/holes/<id>.{toml,patch}` (a `new`, then a `git apply`
of the person's edit), `cases/fix/<id>.{toml,patch}` (a planted finding, then `plan_fix` and `apply_plan` with the case's fix and inputs; every changed or written file is compared with `expected/fix/<id>/<path>`, and the open holes with the case's `[[holes]]`) and `cases/load/<id>/` (an overlay with one mistake, and `expected.txt`: the
sentence, from the generator's load error or, for a path the plan refuses, the plan's stop). To add a
case, write its toml, run the corpus test with `SPELLBOOK_BLESS=1 … -- --nocapture` (it writes
`expected/` and prints the holes), read every file written, paste the holes in, and run it again
without the variable. `corpus/spellbook/README.md` has the layout.
