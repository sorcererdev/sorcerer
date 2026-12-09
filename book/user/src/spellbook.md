# Spellbook

Spellbook keeps a project's conventions as data in `.sorcerer/spellbook/`. Its first milestone
does one thing well: a **generator** writes every file of a convention (a command and its test,
say) after showing you what it will write, and leaves **holes** where the code needs a person,
an agent or a model. Each hole is code that parses and says what belongs there.

Spellbook is the third tool of the suite, after scry and conjure. It **costs nothing and calls no
model**: it needs no key and no `claude`. When conjure is installed, conjure fills holes in the
editor; spellbook itself never spends.

What is here and what is coming (the five parts of spellbook):

| part | state |
|---|---|
| generators with holes | here: `spellbook new`, `spellbook holes`, and `:Spellbook new` in Neovim |
| rules that check the code | here: `.sorcerer/spellbook/rules.toml`, `spellbook check`, and findings on save in the editor |
| fixes (a rule names the generator that repairs a finding), insert edits and `[[uses]]` | here: `spellbook fix` on the command line and, in VS Code and Neovim, the quick fix and the fix key (`ctrl+m f`, `<leader>mf`) |
| owned regions (a list such as a folder's `pub mod` lines, kept between two markers) | here: `.sorcerer/spellbook/regions.toml`, `spellbook sync`, `region-stale` findings in `check`, and in the editor sync on save, the quick fix and **Spellbook: Sync** |
| list inputs, `if`/`for` in templates | here: `type = "list"` inputs, lookup tables in `tables.toml`, and loops and branches in template bodies (see [Loops, branches and lists](#loops-branches-and-lists)) |
| packs (another repository's `.sorcerer/` copied into a project) | here: `spellbook init --pack` (see [Starting from nothing, or from a pack](#starting-from-nothing-or-from-a-pack)), and `spellbook init --update` to take a newer revision of it ([Updating a pack](#updating-a-pack)) |
| suggestions (a convention noticed in your code) | milestone 3 |

## A generator, step by step

A generator is a directory: `.sorcerer/spellbook/generators/<name>/` holding a
`generator.toml` and its `templates/`. The name of the directory is what `spellbook new`
takes. This one writes a command of a Python service and its failing test:

```toml
# .sorcerer/spellbook/generators/command/generator.toml
name        = "Command"
summary     = "A command of a service, with its test"
language    = "python"
examples    = ["spellbook new command --set service=booking --set command=cancel_booking"]

[inputs.app]
type   = "enum"
one_of = "apps"
prompt = "The app (the folder under src/ with main.py)"

[inputs.service]
type   = "enum"
one_of = "services"
prompt = "The service it belongs to"

[inputs.command]
type   = "ident"
prompt = "The command, a verb phrase (cancel_booking, close_table)"

[query.apps]
glob  = "src/*/main.py"
value = "parent folder"

[query.services]
glob  = "src/{= app =}/*/models"
value = "parent folder"

[derive]
Command  = "{= command|pascal =}"
command_ = "{= command|snake =}"
dir      = "src/{= app =}/{= service|snake =}/commands"

[[edits]]
create    = "{= dir =}/__init__.py"
text      = ""
on_exists = "skip"

[[edits]]
create   = "{= dir =}/{= command_ =}.py"
template = "command.py.dt"

# A hole the inputs fill: nobody has to write it.
[holes.purpose]
source = "derived"
value  = "{= command|sentence =}."
```

And a piece of its template, `templates/command.py.dt`:

```text
"""{= ? purpose: text | what this command does =}"""

@dataclass(frozen=True)
class {= Command =}Input:
    {= ? field: ident | its first input =}: {= ? type: type | that input's type =}

class {= Command =}:
    def handle(self, input: {= Command =}Input) -> {= Command =}Output:
        {= ? handle: block | its first case, from the test file beside it =}
```

### The keys

| key | what it is |
|---|---|
| `name`, `summary`, `description`, `examples` | shown by `spellbook list` and `spellbook show` |
| `language` | the language the generator is for; it must be one of the project's languages (every language sorcerer ships counts, so a generator runs in an empty project, see [Starting from nothing](#starting-from-nothing-or-from-a-pack)) |
| `[inputs.X]` | `type`: `ident` (a name in any case style: `cancel_table`, `CancelTable` and `cancel-table` are the same name), `enum` (its values are `one_of` a query over the project's files, `one_of = "roots"` for the aggregates the project has (see [A root as an input](#a-root-as-an-input)), or a fixed list, `choices = ["command", "query"]`, whose `default` must be one of them; not both), `text`, `list` (items in one line of text, read by its `item` pattern, a part checked against a table by `keys_of`, each part described by `[inputs.X.parts.Y]`, see [Loops, branches and lists](#loops-branches-and-lists)), or `picks` (tick boxes over a list in a root's model: `of`, `from`, `made`, `unless`, see [Inputs over a root's lists](#inputs-over-a-roots-lists)); `asked_when`, which root facts the input is asked for, and `remember = true`, which keeps the value in the root's record (same section); `label`, a short name the editors show beside the input (`Feature`), and `help`, one plain sentence shown while it is focused (`prompt`, the older one-string question, stands in for either; an input needs `label` or `prompt`); `allow_new = true` on an enum with `one_of`: a name the query does not find is taken as a new value (below); `optional`; `default`, what the input is when nobody gives it, a template over the built-ins and the inputs before it (below). Inputs are asked in the order the file writes them |
| `[query.X]` | `glob`, a template over the inputs before the one that uses it; `exclude`, an optional list of such templates, paths the query leaves out (`["src/{= app =}/ports/mod.rs"]`); and `value`: `"parent folder"`, `"stem"` or `"path"` of each match. In the glob `*` stays inside one folder and `**` crosses folders; a glob may name folders as well as files |
| `[derive]` | names computed from the inputs, in order; each may use the ones before it |
| `[[edits]]` | `create` (the path, a template), then one of `template` (a file under `templates/`), `text` (written as it is) or `copy` (a file under the generator's `files/`, copied byte for byte, below), and `on_exists`: `"error"` (the default: the plan stops, nothing is written) or `"skip"`; `each = "<input>"` makes one file per ticked item of a picks input (or item of a list input). Or `insert`: lines put in a file that is there (below). Either takes `when_input = { <input> = ["…", …] }`: the edit is made only when that input (or a root's fact) has one of those values (see [Inputs over a root's lists](#inputs-over-a-roots-lists)) |
| `[holes.X]` | `source = "derived"` and `value`: a hole filled from the inputs. Or, with no `source`, `guide = "<name>"`: the hole is filled by a person or a model, and `guidance/<name>.md` beside `generator.toml` is sent with it (see [Holes and who fills them](#holes-and-who-fills-them)) |
| `[[uses]]` | another generator planned into the same plan after this one's edits: `generator` (its id) and `with` (its inputs, templates over this generator's values). Its files, changes and holes join the plan, and it sees the files planned before it (`add-port` uses `port`, then `use-port`, which finds the port `port` just planned). `unless = { exists = "<path>" }` (a template) skips it when that path is on disk or planned already (a folder is there when a file under it is); `first = true` plans it before this generator's own edits, so they may insert into the files it creates (below). A used generator that is missing, a `with` input it does not take, a chain deeper than four or a cycle is refused when the generator loads |
| `[notes]` | `after = ["…", …]`: lines printed once the plan lands (and in `--json` as the plan's `notes`), each a template like a path: what to run next, a file to fill in. A `[[uses]]` chain prints every generator's notes in order, each line once |
| `[[refuse]]` | a shape of the values the generator does not write: `when`, a condition as `{= if … =}` writes it; `for`, the loops it walks first (`["t in tables.tables", "p in t.inlined"]`, each inside the one before; none when left out); `say`, the sentence said each time it holds, a template over the same values. Any that holds stops the plan before anything is written (below) |
| `context` | a key from olifant, the maintainer's earlier project (files a filler reads); kept for a later milestone |

Keys that arrive later (`ast` queries) are refused with a sentence that says so. A slip gets the
word to write instead: `content` → `text`, `pascalCase(x)` → `{= x|pascal =}`, and
`{{ command }}` around a name the generator gives → `{= command =}` (other `{{ … }}` is text, below).

### Copied files

A `copy` edit writes a file from the generator's `files/` folder exactly as it is: a vendored script,
a stylesheet, a font. It is never rendered (a `{= =}` in it stays as it is), and it may be binary:

```toml
[[edits]]
create = "static/vendor/htmx.min.js"
copy   = "files/htmx.min.js"

[[edits]]
create    = "static/fonts/inter.woff2"
copy      = "files/fonts/inter.woff2"
on_exists = "skip"
```

`copy` is always a path under `files/`, fixed (the `create` path is the template); a file missing
from `files/` is refused when the generator loads, and `copy` goes with `create` only. A copied
file that is UTF-8 text is shown and parse-checked like any new file of its language; a binary
one is never parsed, and the plan shows it as `+ static/fonts/inter.woff2  (binary, 48256 bytes)`
(`--json`: `"binary": 48256`, its `text` empty).

### Notes after the plan

```toml
[notes]
after = ["cd {= app|kebab =} && cp .env.example .env", "cargo run"]
```

The lines come after the plan's holes (and before any region note):

```
$ spellbook new app --set app=tracker
app (5 files, 1 hole)
  + Cargo.toml                          (6 lines)
  …
  + migrations/20261122120000_init.sql  (2 lines)
holes:
  schema  migrations/20261122120000_init.sql:2  stmt  the tables and indexes this migration creates
cd tracker && cp .env.example .env
cargo run
```

### Shapes a generator refuses

A generator that cannot write some shape of its values says so before it writes anything, in its
own words, rather than writing files that do not work. Each `[[refuse]]` names the shape and the
way out:

```toml
# .sorcerer/spellbook/generators/persistence/generator.toml
[[refuse]]
for  = ["t in tables.tables"]
when = "t.variant and t.many"
say  = "{= t.address =} is a list under the variant {= t.variant =} of an enum, which the rows file does not write yet: hold the list outside the enum"
```

```
$ spellbook new persistence --set root=Checklist
spellbook: Persistence does not write this, so nothing was written:
  - Checklist.sections.actions.needs.Supplies.amounts is a list under the variant Supplies of an enum, which the rows file does not write yet: hold the list outside the enum
```

The engine knows none of the shapes: it walks `for`, decides `when` and says `say`, over the same
values a template reads (a root, its tables, the kinds), so a pack for any language or tool
refuses what its own templates cannot write. Every sentence that holds is said, each once. A
refusal is checked when the generator loads like a template (a part no value has is named), and
holds no hole. An owned file whose values a refusal meets is left as it is by `spellbook sync`,
and `check` says why (`owned-broken`, with the same sentence).

### Insert edits

An `insert` edit puts lines in a file that is there, where a phrase says:

```toml
[[edits]]
insert = "{= module =}"
at     = "end of parameters in {= Unit =}.__init__"
text   = "{= param =}: {= Port =}"
unless = { matches = "\\b{= param =}: {= Port =}\\b" }
```

| key | what it is |
|---|---|
| `insert` | the file to change, a template. Exactly one of `create`/`insert` per edit |
| `at` | where the text goes: a phrase, or a list of phrases tried in order (the first that resolves wins) |
| `text` / `template` | the lines to insert, rendered as a `create` body is (holes included), indented like what they go next to, in the file's own line ending |
| `unless = { matches = REGEX }` | the edit is left out (`=`) when any line of the file matches the regex (a template, filled first). This is what makes running a generator or a fix twice a no-op |
| `when = { found = PHRASE }` | the edit happens only when the phrase resolves in the file |
| `on_missing` | when the file is not there or no phrase resolves: `"error"` (the default: the plan stops, naming the edit and the phrase) or `"skip"` |

The phrases are `<position> <target>`: `start of`, `end of` (inside the target, before its first
or after its last item), `before`, `after` (outside it).

| target | `end of` means |
|---|---|
| `imports` | after the file's last top-level import (in a file with none, after its leading comments and docstring). When the last block of imports (those with no other line between them) is already in order by its text, the inserted text goes where it keeps that order: `from bistro.booking.ports.table_repository import TableRepository` lands above `from bistro.shared.result import Ok`. A block out of order is left alone and the text goes at its end |
| `function NAME`, `class NAME` | after the last statement of the body, indented like it. `NAME` may be a method, `Class.method` (`Class::method` in Rust). `before` is above the whole definition: its decorators, attributes, type signature and doc comment when the language joins them to it (a Python `@property`, a Haskell signature), so nothing lands between a decorator and its `def`; `after` is below its last line |
| `parameters in FUNCTION` | after the last parameter, with the list's own separator: on the line when the list is written on one line, on a line of its own when it is one per line |
| `call NAME`, `call NAME in FUNCTION` | after the call's last argument, by the same rule; an empty `()` takes the text alone. In Rust a path call is `call Type::new`, and a struct literal `Type { … }` is `call Type` (its fields are its arguments) |
| `marker TEXT`, `first line matching R`, `last line matching R` | `before` or `after` that line (any file, no grammar) |
| `file` | `start of file` or `end of file` |

A target found in several places (two `CloseTable(…)` calls) stops the plan and asks you to
narrow it with `in FUNCTION`. A phrase with no `{= =}` is checked when the generator loads; one
with a value is checked once filled. The structural targets read only the language's query
captures (`@import.path`, `@definition.*`, `@function.inner`, `@parameters`, `@parameter.inner`,
`@comment.outer` and a few more) and its `[syntax] list_separator`, which a list of one item or
none takes; a language you add gets them by having those captures (see [Adding a
language](adding-a-language.md#what-anchors-and-fixes-read)). Spellbook names no language itself.

A plan shows a changed file as `~ path (+3 −1)`, and `--plan` prints its diff. A plan whose every
insert is in place already and that writes nothing new says `nothing to do: every edit is in the
code already` and exits 3.

### New values and the generators a plan needs first

An enum from a query may take a name the project does not have yet with `allow_new = true`; the
plan then makes it, through a `[[uses]]` that only runs when the thing is missing:

```toml
[inputs.feature]
type      = "enum"
one_of    = "features"
allow_new = true
label     = "Feature"
help      = "The feature it belongs to; a new name makes the feature"

[[uses]]
generator = "feature"
with      = { feature = "{= feature =}" }
unless    = { exists = "src/features/{= feature|snake =}" }
first     = true
```

`spellbook new crud --set feature=projects …` in a project with only `accounts` plans the `feature`
generator first (the folder is not there), then crud's own edits, which may insert into the files
the feature just planned: one apply, and the project has the feature. A value is compared with the
choices in snake form, so `Workouts` is the existing `workouts`, not a new feature; a value that is
not a name (`My Feature!`) is refused with `feature: "My Feature!" is not a name …`. Without
`allow_new`, a value the query does not find is refused as before (`feature: "projects" is not one
of: accounts`).

An `allow_new` enum left out takes its `default` (`default = "{= root|plural =}"` gives
`exercises` for `root=Exercise`, even when `accounts` is the only feature), the value the form
shows. With no default it is never decided for you, even with one choice: `spellbook new crud`
without `--set feature=…` stops with `Feature is missing`, since you may mean a new feature.

### The form an editor draws

An editor's generator window draws a form from the generator alone: the control comes from each
input's type, never from a pack key. An `ident` or `text` is a text box, an `enum` a menu (with
`allow_new`, a menu that also takes a new name, shown `new · will be created`), a `list` a row
editor with one column per part (a menu for a part `keys_of` ties to a table, its choices labelled
by the table's `label` column when it has one; text with the part's suggestions otherwise), then a
checkbox column per flag (`Unique`, then the built-in `Optional`). A cell or checkbox whose
`applies_when` does not match the row is left out of that row. A `picks` input is a column of tick
boxes, one per item of the root's list, each `new`, `left out` or `made` (a made one is shown and
cannot be ticked). An input whose `asked_when` does not hold is not in the form at all, and a
remembered input whose value came from the root's record carries the note `from the record`. Each input shows its `label`, and
its `help` while focused, so write the help in the form's words (`The fields each task has, one per
row.`), never the comma syntax. `spellbook show <generator> --form` prints the same form in the
terminal, so you can see what your labels, help, defaults and suggestions look like without an
editor:

```
$ spellbook show crud --form --set model=task --set feature=projects --set fields="title:text,due_on:date"
crud (rust): CRUD, the form
  Feature   menu  projects                new · will be created · accounts, or a new name
  Model     text  task
  Plural    text  tasks                   follows model
  Fields    rows  title:text,due_on:date  name, kind (bool, date, int, text), extra? (unique, accounts)
help:
  Feature   The feature it belongs to; a new name makes the feature
  …
format:
  Fields  Write each as name:kind[:target][:unique][?], separated by commas.
problems:
  …
```

A value shows `(empty)` when nothing gives it; `follows model` marks a default that reads another
input (it changes with that input until you type over it). The problems are one sentence per input,
the sentence the plan would stop with (`Feature is missing` for an empty required input), so a
half-filled form is shown as it stands. A list's problem is its first row's problem, in the same
words the window shows beside that row (`Choose a kind for "date".`). The `format:` lines say how
to write each list as comma text; spellbook builds them from the pattern and the flags, so a pack
never writes the syntax itself.

Both editors draw this form: sorcerer.nvim's window and VS Code's Generate window. VS Code's
keeps no copy of these rules. Each edit in it goes to the server
(`spellbook.formEdit`), which answers with the form, a `given` (what you have edited so far,
which the editor sends back with your next edit and never reads) and `plan_inputs` (what the
plan is made from: what you typed or chose, an input you emptied as empty so its default does
not come back, and each other value the plan would come to itself). A value you did not type
keeps following the inputs it reads until you type over it; a feature or root preselected from
the file you are in is sent to the plan as if you had chosen it. A default over the `timestamp`,
and any default that reads one, is left for the plan to fill: the form shows it empty or
partly filled, and the plan writes the real stamp. An editor that kept a `given` from another spellbook version is told to open the
generator again. (sorcerer.nvim, until it moves onto `spellbook.formEdit`, keeps its form's
values itself and writes a list's comma text on its side; what it sends to the plan is the same.)

A list's rows, the tick boxes and the tables are edited the same way: the editor sends one
change (a cell, a flag, a row added or removed, a box, a rename, a name put back, a judgement)
and the server writes the comma text. Only the row you changed is rewritten, so a row it could
not read stays as you typed it. Changing a row's kind empties a cell that no longer applies
(Points to, once a field is no longer a reference). A blank row you added and have not filled
has no problem and is left out of the plan.

### Defaults

An input's `default` is a template, filled when nobody gives the input. It may use the built-ins
(`project`, `timestamp`) and the inputs written before it in the file; naming a later input or a
derived name is refused when the generator loads (`[inputs.app] default: `command` is not an input
before app …`).

```toml
[inputs.app]
type    = "ident"
prompt  = "The Rust package name"
default = "{= project =}"          # the project folder's name: `sisyphus`

[inputs.title]
type    = "text"
prompt  = "The title on every page"
default = "{= app|title =}"        # `Sisyphus`

[inputs.plural]
type    = "ident"
prompt  = "The table's name"
default = "{= model|plural =}"     # `task` gives `tasks`
```

`project` is the project's root folder's name read as words, in snake form: `sisyphus`, `my-app`
and `my app` give `my_app`. A folder whose words do not make a name (`2048`, which starts with a
digit) gives an empty `project`, and an input whose default fills to nothing is asked for as if it
had no default. A filled default is checked as a given value is: an enum's must be one of its
choices (or a name, with `allow_new`). A value you give always wins over the default. In the editors' input boxes a
default that reads only the built-ins comes typed in; one that reads an earlier input is filled by
the plan when you leave the input empty.

### Templates

- `{= name =}` is an input's or a derived name's value, as it was typed.
- `{= name|filter =}` writes it in a case style: `snake` (`cancel_table`), `pascal`
  (`CancelTable`), `camel` (`cancelTable`), `kebab` (`cancel-table`), `upper` (`CANCEL_TABLE`),
  `sentence` (`Cancel table`), `words` (`cancel table`), `title` (`Cancel Table`: each word
  capitalised, joined by a space, so `{= project|title =}` in a folder `my_app` is `My App`).
  `plural` makes the last word plural and writes snake form: `task` gives `tasks`, `box` `boxes`,
  `match` `matches`, `category` `categories`, `day` `days`, `weigh_in` `weigh_ins`. It follows a
  simple rule (after `s x z ch sh` add `es`, a consonant then `y` becomes `ies`, else add `s`) with
  no list of irregular words, so a default made with it is one you can edit. Filters apply left to
  right: `{= model|plural|pascal =}` is `WeighIns`.
  `quote_doubled` is not a case style: it keeps the text and writes each `'` twice, for text
  inside a single-quoted string (`a person's data` gives `a person''s data`). A language file
  uses it where its placeholder sits in such a string.
- `{= ? name: kind | instruction =}` is a hole. The same hole may appear in several places (and
  several files); it is one hole, with one kind and one instruction. The instruction is plain
  text: no quotes, backslashes, braces or new lines, since the placeholder puts it inside a string.
- `{= project =}` is built in: the project folder's name as a snake-case name (see
  [Defaults](#defaults)).
- `{= timestamp =}` is built in: the time the plan was made, in UTC, as `YYYYMMDDHHMMSS`
  (`20261122120000`), the way migration tools name their files. It only ever goes up in a project:
  when the clock has not moved past the last timestamp a generation was applied with, the next is
  one second later. So `spellbook new crud …` then `spellbook new add-field …`, pasted and run in
  the same second, write `20261128185718_create_bodyweight.sql` and
  `20261128185719_add_fields_to_bodyweight.sql`, and the migrations run in the order you made them.
  The last one is kept in `.sorcerer/state/spellbook/timestamp`; a plan you only look at (`--plan`)
  uses none up. It works in paths, `[derive]`, templates and notes without being declared, and
  `--set timestamp=20260101093000` fixes it (a test, or a re-run that must name the same file); a
  timestamp you give is not kept as the last. A `[[uses]]` chain shares one timestamp. A generator
  that declares its own `timestamp` input has that instead. It is not recorded among the inputs.
- Another template language's marks are text: an askama or Jinja page keeps its `{{ title }}`,
  `{% for item in items %}` and `{% block content %}` as written, and the HTML grammar reads them
  as text, so the page still parses. Only `{{ name }}` around one of the generator's own names is
  refused (it is almost surely `{= name =}` written the other way).
- A template file (and an insert's `text`) may loop and branch: `{= for =}`, `{= if =}`, below.
  Paths, `at`, `unless`, `when`, `with`, `[derive]`, `[holes.X]` values, notes, regions and fixes
  are one line of values: a `{= for =}` or `{= if =}` there is refused ("`{= if =}` works only in a
  template body").

### Loops, branches and lists

A `list` input takes several items in one line of text. Its `item` is the pattern of one item:
parts separated by `:`, each `{part}`, or `{part?}` when it may be left out (those come last).
A `?` after an item sets its built-in flag `optional`; a declared flag is a word after the parts
(`title:text:unique`, below). `keys_of` names a part whose value must be a row of a lookup table:

```toml
[inputs.fields]
type    = "list"
item    = "{name}:{kind}"
keys_of = { kind = "kinds" }
prompt  = "The fields, name:kind with ? when it may be empty (name:text,price_cents:int,notes:text?)"
```

```
$ spellbook new repository --set model=dish --set fields="name:text,price_cents:int,available:bool,notes:text?"
```

Each part is a name with no spaces. A typo stops the plan before anything is written, with one
plain sentence for the first item that is wrong, the same sentence the editor's form shows beside
that row, then how to write the value:

```
spellbook: "flaot" is not a kind: choose bool, int or text.
  give it with --set fields=VALUE
  Write each as name:kind, separated by commas.
```

The sentences, for `item = "{name}:{kind}:{target?}"` with the labels below:

| item | sentence |
|---|---|
| `date` | `Choose a kind for "date".` |
| `due:dat` | `"dat" is not a kind: choose bool, int, reference or text.` |
| `project:ref` | `Choose what "project" points to.` |
| `owner:ref:people` | `"people" does not exist yet: make it first with crud.` (`must_exist`) |
| `title:text:projects` | `"title" is text, so it points to nothing: clear "projects".` (`applies_when`) |
| `done:bool:unique` | `"done" is bool, so it cannot be unique: clear Unique.` |
| `owner:ref:people:unique` | `"owner" is reference, so it cannot be unique: clear Unique.` (a menu's value is called by its label's words) |
| `My Field!:text` | `"My Field!" is not a name: use letters, digits and _.` |
| `a:text,,b:int` or `a:text,` | `There is an empty item: remove the extra comma.` |
| `a:text:x:y` | `"a:text:x:y" has too many parts.` |

An empty part a row needs is asked for with its label: `Choose a <label> for "<name>".` for a part
with a menu (`keys_of`), `Choose what "<name>" <label>.` for a typed one whose `label` you wrote,
so a typed part's label reads best as a verb phrase (`Points to`). A typed part with no `label` is
called by its name, as a noun: `Choose a target for "owner".` and `"title" is text, so it has no
target: clear "projects".` A flag word is read as the flag wherever it ends an item, so a target
cannot be named like one (a table called `unique` cannot be pointed to). The choices of a menu are listed by their `label`
column's words before the `:` (`reference: points to a row in another table` is `reference`),
else by their keys. The line `Write each as …` is built from the pattern and the flags; it also
follows `Fields is missing` when the list is not given. An `optional = true` list may be left out:
it has no items. Passed
through `[[uses]]` (`with = { fields = "{= fields =}" }`) the list arrives as you typed it, and the
used generator reads it again with its own pattern.

**Each part** may be described for the editors' row editor by `[inputs.X.parts.Y]`: `label` (the
column's name, and the word the problems use), `help` (a sentence shown while the part is
focused), `suggest`, words to offer and `query:<name>` for every value a `[query.<name>]` of the
generator finds (the Neovim window offers them in a picker, with `other…` for any other text), and
`applies_when`. Suggestions are offered, never enforced (`keys_of` is what
enforces); a part that is not in `item` is refused when the generator loads. `query:roots` offers
the aggregates' names.

`except = ["ref"]` on a part `keys_of` ties to a table leaves those keys out of the part's menu,
and an item naming one is refused with the menu's sentence, which lists only the keys offered:
`"ref" is not a kind: choose bool, int or text.` One kinds table can so serve a generator that
must not offer every kind. The keys must be rows of the table, and only a part with `keys_of` may
have `except`, or the generator does not load (`[inputs.fields.parts.kind] except: "rf" is not a
row of [kinds], which part kind takes`).

`applies_when = { <part> = "<value>" }` (or a list, `{ kind = ["text", "int"] }`) says which rows
the part is for: the form shows its cell only on those rows. On such a row the part is needed even
when the pattern marks it `?` (the `?` only lets the comma text leave it off the end); on any other
row it is not needed, even when the pattern requires it, and filling it is a problem (`"title" is
text, so it points to nothing: clear "projects".`). The parts it names must be other parts of the
pattern, and a value of a part `keys_of` ties to a table must be a row of that table, or the
generator does not load.

**Flags** are on-or-off marks on an item, a checkbox column each in the form. A declared flag is
written as a word after the parts, `:unique`; the built-in `optional` is the `?` at the end:

```toml
[inputs.fields.flags.unique]
word         = "unique"          # left out: the flag's name
label        = "Unique"
help         = "No two of your rows may have the same value here, such as a project's name."
applies_when = { kind = ["text", "int", "float", "date", "datetime"] }

[inputs.fields.flags.optional]   # the built-in `?` flag: only its words are set here
label = "Optional"
help  = "The field may be left empty."
```

Reading an item takes the `?` off the end, then any trailing flag words (in any order), then
splits the rest into parts: `title:text:unique`, `title:text:unique?` and
`project:ref:projects?` all read. A template sees each flag beside `optional`
(`{= if f.unique =}`). The flags are drawn in the order the file writes them, `optional` last. A
flag may not be named like a part, two flags may not share a word, `[inputs.X.flags.optional]`
takes only `label` and `help`, and a flag's word may not be a row of a table a part takes (with
`keys_of = { kind = "kinds" }`, a flag written `:text` would read as a kind), or the generator does
not load. A flag set on a row its `applies_when` does not match is a problem for that row.

`must_exist = { query = "<name>", made_by = "<generator>", when = { <part> = "<value>" } }` makes a
filled part name something the project has: the part must be one of the values `[query.<name>]`
finds (compared as names, so `Exercises` names `exercises`), or the plan stops before anything
is written, naming the generator that would make it. `when` (optional) limits the check to items whose other part has that value; an empty part is
never checked.

```toml
[inputs.fields]
type    = "list"
item    = "{name}:{kind}:{target?}"
keys_of = { kind = "kinds" }
label   = "Fields"
help    = "The fields each model has, one per row."

[inputs.fields.parts.target]
label        = "Points to"
help         = "The table this field refers to, such as projects."
applies_when = { kind = "ref" }
must_exist   = { query = "tables", made_by = "crud", when = { kind = "ref" } }
```

```
$ spellbook new crud --set model=workout --set fields="name:text:unique,exercise:ref:exercises"
spellbook: "exercises" does not exist yet: make it first with crud.
  give it with --set fields=VALUE
  Write each as name:kind[:target][:unique][?], separated by commas.
```

Here `name:text:unique` is not checked (its kind is not `ref`), and the plan stops on `exercises`
until a crud has made that table.

**Lookup tables** live in `.sorcerer/spellbook/tables.toml`, beside `generators/`: a table of
rows, each row a table of text cells. Spellbook knows nothing of the columns; they are yours (or
the pack's):

```toml
[kinds.text]
rust = "String"

[kinds.int]
rust = "i64"

[kinds.bool]
rust = "bool"
```

A table may not have the name of a generator's input, and a cell is always text. A table a part's
`keys_of` names may have a `label` column: the form's menu shows it beside each choice
(`ref`: `reference: points to a row in another table`), and the problems name a choice by the
label's words before the `:`.

In a template body:

```
{= for f in fields =} … {= end =}               f is one item; loop.first, loop.last, loop.index inside
{= for f in fields distinct kind =} … {= end =}  the first item for each kind only
{= if COND =} … {= elif COND =} … {= else =} … {= end =}
{= f.name =}   {= f.name | pascal =}   {= kinds[f.kind].rust =}   {= loop.index =}
```

- An item has its pattern's parts (a part left out is empty), then its flags (each declared flag,
  then `optional`). `loop.index` counts from 1.
- A loop walks a name or a path to a list: `{= for t in root.types =}` walks a part of a record,
  and inside it `{= for f in t.fields =}` walks a part of the outer loop's item. A path that ends
  on something that is not a list is refused: "`{= for f in t.name =}` (line 4): `t.name` is not
  a list". For now a generator's loop still walks a list input by its bare name; a path is for
  the domain model's values (see "The domain model").
- `distinct part` after the list keeps only the first item for each value of that part, in the
  list's order: over `a:text,b:int,c:text`, `{= for f in fields distinct kind =}{= f.name =}
  {= end =}` writes `a b ` (`loop.last` and `loop.index` count the kept items). It writes each
  kind's import once, however many fields have the kind. The part must be text: one of the
  pattern's parts for a list input (not a flag), a text part for a list of the model. Anything
  else is refused when the generator loads: ``{= for t in root.types distinct fields =}` (line
  1): `distinct` keeps one item for each value of a text part, and a type of `root` has the text
  parts depth, form, name, parent, parent_field``.
- A condition is a value alone (a flag is itself; text and lists hold when not empty, so
  `{= if notes =}` tests an optional input) or `==` / `!=` between values and `"quoted text"`,
  joined by `not`, `and`, `or` (in that order of binding: `not a and b or c` is
  `((not a) and b) or c`). There are no parentheses; split the condition with `elif`. A flag is not
  compared with `==`; test it with `if` or `not`.
- `kinds[f.kind].rust` looks a row up by an item's part and reads a column. The part must be one
  `keys_of` names for that table, and every row must have the column, so every lookup a plan meets
  has a cell.
- `[key]` after a list of the model picks the item whose `name` is the key:
  `{= tables.tables[t.parent].type =}` is the type of `t`'s parent table (`Entry` for `sets`).
  Only a list whose items have a `name` may be picked from; any other is refused when the
  generator loads (``t.inlined[t.name]` (line 2): an inlined value of `tables` has no name to
  pick it by; walk `t.inlined` with `{= for … in t.inlined =}``). A name no item has stops the
  plan with the list and the names it has: ``tables.tables[Workout]` (line 2): no item named
  Workout (the items are workouts, entries, sets)``.
- `{= if kinds[k.kind].import =}` holds when the cell is not empty, as for any text: a kind
  whose import cell is `""` writes nothing in the branch.
- **A line holding only a control tag** (`for`, `if`, `elif`, `else`, `end`) and spaces is removed
  whole, its newline too: a loop over four fields writes four lines, no blank ones. Tags on a line
  with other text stay inline: `{= if not loop.last =}, {= end =}`.
- A hole may sit inside an `if` (it is in the plan only when its branch is taken), never inside a
  `for` (it would repeat).

bistro-rs's `repository` generator writes a struct with one field per item:

```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct {= model|pascal =} {
    {= for f in fields =}
    {= if f.kind == "bool" =}
    /// Defaults to false.
    {= end =}
    pub {= f.name =}: {= if f.optional =}Option<{= kinds[f.kind].rust =}>{= else =}{= kinds[f.kind].rust =}{= end =},
    {= end =}
}

/// The table's columns, in the struct's order.
pub const COLUMNS: &str = "{= for f in fields =}{= f.name =}{= if not loop.last =}, {= end =}{= end =}";
```

With the `fields` above it writes:

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dish {
    pub name: String,
    pub price_cents: i64,
    /// Defaults to false.
    pub available: bool,
    pub notes: Option<String>,
}

/// The table's columns, in the struct's order.
pub const COLUMNS: &str = "name, price_cents, available, notes";
```

Mistakes in a template are found when the generator loads, with the template line: a `for` or `if`
with no `end`, an `end` that closes nothing, an `else` outside an `if`, a loop over an input that is
not a list, a loop item named like an input, a part the pattern lacks
(`` `f.colour` (line 2): an item of `fields` has the parts name, kind, optional ``), a column a row
lacks, a lookup by a part `keys_of` does not check, and a hole inside a loop.

## The generators of the corpus

The repository ships two small projects with generators you can read and copy, in
`corpus/spellbook/` (and `starter`, an empty project, below in [Starting from
nothing](#starting-from-nothing-or-from-a-pack)). `bistro` is Python (`command`, `query`, `port`, and the two its fix uses:
`use-port`, which inserts a port into a command and its test, and `add-port`, which uses `port`
then `use-port`); `bistro-rs` is Rust (`command`, `port`, `use-port`, `add-port`, and
`repository`, a struct over a list of fields, above). Take bistro's
`command` end to end (on a project whose `commands-exports` region is not set up; once it is, the
`__init__.py` row reads `~ … (region commands-exports: +1 −0)`, see
[Owned regions](#owned-regions-and-spellbook-sync)):

```
$ spellbook new command --set command=cancel_table
command (2 files, 3 holes)
  = src/bistro/booking/commands/__init__.py            (exists, skipped)
  + src/bistro/booking/commands/cancel_table.py        (30 lines)
  + src/bistro/booking/commands/cancel_table__test.py  (12 lines)
```

`cancel_table.py` holds its input, a failure, a `handle` and the placeholders `todo_field`,
`object` and `raise NotImplementedError("hole handle: its first case, from the test file
beside it")`; `cancel_table__test.py` calls it with `todo_field="1"` and runs red until the holes are
filled. `spellbook holes` lists four places (`field` is in both files), and three once you have
replaced the `handle` line. Undo that edit, so the placeholder is back, and the hole is listed again
(and counted in the status), wherever in the file it now stands: a hole is open whenever its
placeholder is there.

The Rust `command` writes `src/booking/commands/cancel_table.rs` the same way, its `handle` body a
`todo!("hole handle: …")`. Its `pub mod cancel_table;` line in `commands/mod.rs` is the `modules`
region's (see [Owned regions](#owned-regions-and-spellbook-sync)): once the region is set up, the line
is in the same plan, so the new file compiles at once (with an unused-variable warning) and its test
fails red, as the convention intends.

### Writing your first generator

1. Copy a generator that is close to what you want:
   `cp -r corpus/spellbook/bistro/spellbook/generators/command .sorcerer/spellbook/generators/job`.
2. Open `generator.toml` and change the `name`, `summary`, `description` and `examples`, the `dir`
   in `[derive]` and the `create` paths in `[[edits]]`.
3. Change a template in `templates/`: replace the code you do not want and keep the
   `{= ? name: kind | what belongs here =}` holes where a person decides.
4. Run `spellbook show job`: it lists the inputs with their choices, what each edit creates and every
   hole, with the derived ones marked. A mistake in a key or a template is named here, with the file.
5. Run `spellbook new job --set job=nightly_report --plan`: it prints the files and holes and writes
   nothing. Take off `--plan` when it reads right.

## The domain model

Spellbook can read a hand-written aggregate from plain code, with no annotation or macro: a root,
the types it owns, the other roots it refers to, its owner, and its public methods that change
it. A generator takes an aggregate as an input and its templates walk what was read (see [A
root as an input](#a-root-as-an-input)), and you can check it at any time. Where a
type is and what its name says decide what it is; the pack says how in one file,
`.sorcerer/spellbook/model.toml`:

```toml
roots     = "src/features/{feature}/domain/*.rs"   # where aggregates live, one per file
exclude   = ["src/features/accounts/**", "**/mod.rs", "**/*_test.rs"]
id        = "{= name =}Id"        # a root has a field of its own id type
reference = "{= target =}Id"      # an id of a type defined in another file
owner     = "UserId"              # a root with a field of this type is one person's
kinds     = { table = "kinds", type = "rust", also = "accepts", import = "import" }
fields    = "public"              # generated code reads and writes fields directly
stored    = "src/features/{= feature =}/ports/{= name|snake =}_repo.rs"
constructor = "new"               # the function that makes a new root
edit        = "edit"              # the changing method that edits a root's own values
```

Key by key:

- **`roots`** (required) is a path pattern, as a rule's `files`: `*` is part of one name, `**`
  any folders, and `{feature}` (required) is the feature's folder. Every file it matches is read
  as one aggregate.
- **`exclude`** lists patterns of files `roots` matches that hold no aggregate.
- **`id`** and **`reference`** (both required) are templates with one slot and no filter. They
  are read both ways: `{= target =}Id` writes `ExerciseId` for `Exercise`, and reads `ExerciseId`
  as a reference to `Exercise`.
- **`owner`** is the type that makes a root one person's. Leave it out and every root is shared.
- **`kinds`** (required) names the table in `tables.toml` that lists the field kinds, the column
  holding each kind's type (`type`), and a column of other types it accepts, separated by spaces
  (`also`). The table must exist. `import` (optional) names the column holding the line a file
  brings the kind in with (`use time::Date;`, `""` for a kind that needs none); spellbook never
  reads the line, it only sorts the kinds a root uses by it (`used_kinds`, in [A root as an
  input](#a-root-as-an-input)). Every row must have the column: "kinds: import = \"import\": row
  `bool` of the kinds table has no `import` (write import = \"\" for a kind that needs none)".
- **`fields`** says what every field of a root and of its owned types must be. The one value
  is `"public"`: the pack's generated code builds a value as a struct literal (`Set { reps,
  weight }`) and reads `set.reps`, so each field must be written with one of the language's
  `public` words (`pub reps: u32`). Any other value is refused: `fields = "private": write
  fields = "public", or leave fields out`. Leave it out and nothing is checked.
- **`rebuild`** is the function each type rebuilds itself with from stored values, without
  re-running its rules (`rebuild = "from_parts"`), for a pack that keeps fields private and
  rebuilds through a function instead. A type without it is flagged. Leave it out and nothing
  is checked.
- **`stored`** is where a root's repository lives, filled with `feature` and `name`. A reference
  to a root without one is shown "not generated yet".
- **`constructor`** names the public function, with no receiver, that makes a new root. A root
  without it is still an aggregate: the screen says `no constructor new: create is left out`,
  and a use-case step writes no create for it. Leave the key out and no constructor is read.
- **`edit`** names the changing method that edits a root's own values (the pack's edit page
  calls it). Leave it out and no method is the edit.

A key `model.toml` does not take is refused with the nearest one it does, naming the file:
"model.toml: `rots` is not a key; did you mean `roots`?". Every generator that reads the
aggregates (a root input, `query:roots`, `must_exist` over `roots`) reports the same problem
until it is fixed; the others load as usual.

### How a file is read

The language's shape captures read the file's top-level types (see [adding a
language](adding-a-language.md#what-the-domain-model-reads)); a type inside a module or a
function is never read, so test helpers in `mod tests` never become part of the model.

- **The root** is the one public struct with a field of its own id type (`id: WorkoutId` in
  `Workout`) that no other type in the file reaches. A type the root's fields reach may have its
  own id too (`Entry { id: EntryId, … }` held in `entries: Vec<Entry>`): it is owned, a child
  addressed by its id, not a second root. A file with no root says so and names the id it looked
  for, from the file's name: "no public struct has a field of its own id type (WorkoutId for
  Workout)". A file with two unrelated ones says "holds two roots, Workout and Plan: keep one
  aggregate per file", and neither is offered. A generic root (`struct Workout<T>`) is not a
  root: what `T` is cannot be read. Two files of one feature whose roots share a name are each
  not read: "Exercise is also the root of src/features/exercises/domain/exercise_v2.rs, in the
  same feature: keep one".
- **Each field** is tested in this order, and the first test that holds decides:
  1. its type is the type's own id;
  2. its type is the owner type (so `UserId` is the owner, not a reference);
  3. its type is a kind: the last path segment (`time::Date` is `Date`) matches the core of a
     kind's `type` cell or a word of its `also` cell (a field's `usize` is `int` when `int`'s
     `accepts` lists it; a method's parameter of the language's position type is a position,
     never a kind). When two kinds name a type, the first by key wins;
  4. its type is defined in the same file: an **owned** type. In the language's `many` wrapper
     (`Vec<Entry>`) it is many and ordered; plain or in `optional` (`Option<Entry>`) it is one.
     An id type written in the file (`pub struct WorkoutId(Uuid);`) is never owned: held by
     another type (`workout: WorkoutId` in `Entry`) it goes on to the next test;
  5. its type follows `reference`: a **reference** to that root (`Option<ExerciseId>` is an
     optional one). An id of a type in the same file refers to that type, in this feature.
- **Owned types** are found by walking from the root's fields, depth first, so a type in the
  file that no field reaches (an error enum) is not owned. The fields an enum's variants hold are
  walked after every plain field, so a type that a plain field and a variant both hold takes its
  holder, its `optional` and its depth from the plain field (`spare: Option<Weight>` beside
  `Load::Added { weight: Weight }` makes `Weight` an optional part held by `spare`). An owned enum
  is shown with its variants (`unit: one of Kg, Lb`); a variant that holds fields is marked `(…)`,
  and what its fields own or refer to is drawn under the enum. Each root owns
  the types in its own file: an `Entry` in `workout.rs` and another in `routine.rs` are two types.
- **A reference** resolves against every root in the project, a root in a file that is not
  read included. One whose root is not written yet is still a reference, shown "(not written
  yet)". When two features have a root of that name, a path naming the feature settles it, as
  written (`crate::features::exercises::…::ExerciseId`) or as the file imports the bare name
  (`use crate::features::exercises::domain::exercise::ExerciseId;`); otherwise it is a problem:
  "Exercise is a root in catalog and exercises: import ExerciseId from the one you mean, or write
  its path".
- **Changing methods** are the root's public methods whose receiver changes it (`&mut self`,
  `&'a mut self`, `self: &mut Self`), or consumes it and gives itself back (`self` or `self:
  Self` returning `Self`, bare or in a `Result`). A method taking `&self` is not one. Their
  parameters are read as fields are; `mut name: String` is the parameter `name`, and a reference
  parameter (`exercise: ExerciseId`) knows its root as a field does. The one `edit` names is
  marked as the edit.
- **The constructor** is the public function with no receiver that `constructor` names and that
  gives a new root: `Self` or the root's own name, bare or as a `Result`'s value (`pub fn new(…)
  -> Result<Self, WorkoutError>`). A private one, or one taking `self`, is not read. Its
  parameters are read as a method's are.
- **Errors.** When a method or the constructor returns a `Result` whose error is an enum in the
  same file (`enum WorkoutError { NoSuchEntry, BadReps(u32) }`), its variants are read, each with
  whether it holds data. An error defined in another file has no variants read.
- **Shared or one person's.** A root with any field of the `owner` type, in any wrapper (or in
  an enum variant), is one person's; any other is shared. `Exercise` with no `UserId` is
  shared, `Workout` with `owner: UserId` is one person's, and so is a `Workout` with `owner:
  Option<UserId>`: its owner line then says `(owner is optional: rows without one are not shown
  to anyone)`. The datum's `shared`, every reference to the root and its record give the same
  answer. A reference names a part of this aggregate only when it names a type this file
  defines, bare: an imported or path-qualified id (`use …::exercises::…::ExerciseId`) names
  that other root even when this file has a type of the same name. A child of this file
  (`EntryId`) is as its root is. A root not written yet, or in two features, is neither shared
  nor a part: generated code then checks it as one person's.

A field that passes no test is **not understood**: it is listed among the problems, the file is
still an aggregate, and a step that needs the field stops there. When a step stops on several
such fields it names them all at once, one line each under `the model has 2 fields it cannot
read:`, so one edit of the file can mend them together. The cases with their own sentence:

| written | why |
|---|---|
| `Option<Vec<Entry>>` | write Vec<Entry>: an empty list already says there are none |
| `Vec<Option<Entry>>` | only one wrapper is read: write Vec<Entry> or Option<Entry> |
| `Vec<ExerciseId>` | a list of references needs an owned type: Vec<Entry> with entry.exercise |
| `HashMap<String, Tag>` | HashMap<String, Tag> has generic arguments that cannot be read |
| `Vec<parts::Entry>`, `Entry` in `mod parts` | Entry is defined inside a module: move it to the top of the file |
| a type the file does not define | Foo is not a kind, a type in this file or a reference (…Id); the kinds' types are bool, time::Date, f64, i64 and String |
| a method's `e: E` | the parameter e: E is not understood |
| a method's `title: impl Into<String>` | the parameter title: impl Into<String> is not understood |

The list at the end names the type cell of each row of the kinds table, as written (a
`crate::…` path shows only its last segment), once each, and leaves out a row with no type (such
as `ref`): it tells you which types would have been read.

A parameter written `&str` is a kind only when the kinds table lists `&str` (the pack's `text`
accepts it).

With `fields = "public"`, each field of the root and its owned types that is not public is a
problem of its own: "Entry.note is private: this project's generated code reads fields directly
(write it pub)". The last words come from the language's first `public` word; `pub(crate)` is
not one, so it counts as private. Every such field is named in one reading, so one pass over the
file mends them all. An enum's variant fields are not checked: they are as visible as the enum.

A type without `rebuild`'s function is flagged "Entry has no from_parts: generated code cannot
rebuild it", and an owned type holding the type above it "Plan holds the type that holds it".

### What was read

Design §6.1's file, with a constructor `new`, an `edit` and the error enum `WorkoutError {
NoSuchEntry, BadReps(u32) }`, reads as:

```text
Root        Workout                 src/features/workouts/domain/workout.rs
  fields    performed_on: time::Date, notes: Option<String>
  owner     owner → User
  constructor new(owner, performed_on, notes)
  owns      entries: many Entry (ordered)
              refers exercise → Exercise   (exercises · shared · not generated yet)
              owns   sets: many Set (ordered)
                fields reps: u32
                owns   weight: Weight
                  fields value: f64
                  owns   unit: one of Kg, Lb
  methods   add_entry(exercise) · refuses NoSuchEntry, BadReps
            log_set(entry, reps, weight) · refuses NoSuchEntry, BadReps
            edit(performed_on, notes) · used by update
```

A root's values are listed as written; under each owned type sit its own values (`fields`, left
out when it has none), then what it owns and refers to, in written order. A root with no owner
field shows `owner     none (shared)`. A reference says whether its root is `shared` or `one
person's`. The constructor line is left out when `model.toml` names no constructor, and reads
`no constructor new: create is left out` when the root has none. Each method is on its own line,
with the variants of its error enum (`· refuses …`) and `· used by update` on the edit method
(the one `model.toml`'s `edit` names: the update use case and the edit page call it).

A root's name is how you name an aggregate: `Workout`, or `workouts::Workout` when two features
have a root of that name. Menus label each as `workouts · Workout`.

### `spellbook model`

```
spellbook model                 the aggregates found, and the matched files that are not one
spellbook model Workout         what was read of one (`workouts::Workout` when two features have a Workout)
spellbook model FILE            the same for a file; for one that is not an aggregate, why
spellbook model … --json        the aggregate (or, for the list, {"aggregates": [...]}) as JSON
```

The list is a line per aggregate, then the files the `roots` pattern matched that are not read
as one, each with its reason:

```text
exercises · Exercise   src/features/exercises/domain/exercise.rs
workouts · Workout     src/features/workouts/domain/workout.rs

not aggregates:
  src/features/workouts/domain/plan.rs   holds two roots, A and B: keep one aggregate per file
```

`spellbook model Workout` prints the screen above, then `problems:` and a line each when
something could not be read. A name that is nobody's, or two features' (it then lists the
spellings), and a file that is not an aggregate, print their sentence and exit 1. A name whose
root is in a file that is not read prints that file and why ("src/features/plans/domain/plan.rs:
holds two roots, Plan and Routine: keep one aggregate per file"). A project
without `model.toml` exits 2. A name holding a `/`, a `\` or a `.` is taken as a file.

### A root as an input

A generator takes an aggregate as an ordinary enum input over spellbook's own query `roots`:

```toml
[inputs.root]
type   = "enum"
one_of = "roots"
label  = "Root"
help   = "The aggregate to read"
```

Its choices are the aggregates `spellbook model` lists, by root name (`Workout`; `catalog::Exercise`
and `exercises::Exercise` when two features have an `Exercise`), and it is given like any other:
`spellbook new peek --set root=Workout` (any case: `root=workout` is the same root). A file that
is not an aggregate offers nothing: a file with two roots is in no menu. A root input cannot be
`optional` (a template reads its model): `[inputs.root] one_of = "roots" cannot be optional: a
template reads its model`. A list part with `must_exist = { query = "roots" }` takes a root's
bare name even when two features share it. A generator may not declare its own `[query.roots]`, and one that
reads `roots` (as `one_of`, `query:roots` or `must_exist`'s `query`) needs the project's
`model.toml`, or it does not load: `[inputs.root] one_of = "roots" reads the aggregates, and this
project has no .sorcerer/spellbook/model.toml: the pack declares where aggregates live`.

The plan stops when the name gives no single aggregate:

| given | stop |
|---|---|
| a name two features share | `"Exercise" is a root in catalog and exercises: write catalog::Exercise or exercises::Exercise.` |
| a root in a file that is not an aggregate | `root: src/features/plans/domain/plan.rs: holds two roots, Plan and Routine: keep one aggregate per file` |
| a name no file has | `root: no aggregate is named "Nope" (spellbook model lists them)` |

**In a one-line template** (a path, `[derive]`, a default) the input is the root's own name,
never the feature it was spelled with: `create = "peek/{= root|snake =}.txt"` writes
`peek/workout.txt`, and `peek/exercise.txt` for `catalog::Exercise` (give the feature its own
input when a path needs it). Beside it, a one-line template has the root's feature and three
facts, each `true` or `false`, named after the input:

| name | for `Workout` | for `Exercise` |
|---|---|---|
| `root_feature` | `workouts` | `exercises` |
| `root_shared` | `false` | `true` |
| `root_has_constructor` | `true` | `false` (no `new`) |
| `root_has_edit` | `true` | `false` |

The facts are what an input's `asked_when` and an edit's `when_input` test (see [Inputs over a
root's lists](#inputs-over-a-roots-lists)). A `[[uses]] with` passes the value on as given, so
`catalog::Exercise` still names one root in the generator it calls. **In a template
body** it is the model that was read, a record; write its name as `{= root.name =}`. A bare
`{= root =}` in a body is refused when the generator loads: ``{= root =}` (line 1): write
`root.name`: `root` is a model``. The record holds:

| part | what it is |
|---|---|
| `name`, `feature`, `file`, `id` | `Workout`, `workouts`, its file, `WorkoutId` |
| `owner`, `shared` | the owner field's name (`owner`), empty when there is none; `shared` is a flag, set when there is no owner |
| `types` | the root and every owned type, root first, each a type (below) |
| `fields`, `values`, `owns`, `references` | the root's own fields: all, its kinds' values, its owned types, its references |
| `all_references` | every reference at any depth, each a field with `in`, the type that holds it, and `variant`, the enum variant it is in (empty for a type's own field): a reference in `enum Load { Assisted { by: ExerciseId } }` is listed with `in` `Load`, `variant` `Assisted` and `address` `Load.Assisted.by` |
| `methods` | the changing methods: `name`, `receiver` (`changes` or `consumes`), `params` (each a parameter, below), `returns`, `error`, `error_variants` (each `name` and the flag `has_data`; none when the error is not an enum in this file), the flag `edit` (it is the edit method), and where it acts: `acts_on`, `counts` and the flag `one_path` (see [Where a method acts](#where-a-method-acts)) |
| `edit` | the edit method's name (`edit`), empty when the root has none |
| `constructor` | one record: `name`, `params`, `returns`, `error`, `error_variants`, as a method's; every part empty when the root has no constructor, so test `{= if root.constructor.name =}` |
| `problems` | what was not understood: `type`, `field`, `why` |
| `used_kinds` | each kind a field of any type uses, an enum variant's fields included, once, each `{ kind }`; an id, an owned type and a reference have no kind and are left out. Ordered as a formatter orders import lines: by the text of the kinds table's `import` column (`model.toml`'s `kinds.import`), byte by byte, so a kind with an empty import comes first, then by key; by key alone when no import column is named |

A parameter (of a method or the constructor) has `name`, `address` (`Workout.log_set(reps)`,
`Workout.new(owner)`), `role`, `kind`, `type`, `core`, the flags `many` and `optional` read as a
field's are (`due_on: Option<time::Date>` is optional, core `Date`, kind `date`), and for a reference `target`,
`target_feature` and the flags `target_shared` and `target_part`. Its `part` is the part of this
aggregate whose id it is (`Entry` for `entry: EntryId` in `Workout`), empty otherwise. A
parameter of the language's position type (its `[shape]` `position`, `usize` in Rust) has the
role `position`: a place in a list, counted from 0. A field of that type is read as any other.

A type has `name`, `parent` and `parent_field` (the type and field that hold it, empty for the
root), `many` and `optional` (flags: how its holder holds it), `depth` (`0` for the root), `form`
(`struct` or `enum`), `variants` (each `name` and the flag `with_data`), its `fields`, `values`,
`owns` and `references`, and `id_path`: the parts with an id of their own that hold it, outermost
first, each `{ name }` (the root and the type itself left out; `Set` in an `Entry` with an id
gives `Entry`). A field has `name`, `address` (its type and name, `Set.reps`), `role` (`id`, `owner`, `value`, `owned`, `reference`
or `unknown`), `kind` (a row of the kinds table, for a value), `type` (as written), `core` (the
type inside its wrappers), `target` and `target_feature` (for a reference), and the flags `many`,
`optional`, `written` (the target is written), `stored` (its repository exists) and
`target_shared` (the target root has no owner; no when it is one person's, or not known) and
`target_part` (the reference names, bare, a type this file defines other than its root, such as
`entry: EntryId` in `Workout`; no for an imported or path-qualified id, and when not known). A template checking that a reference is the
person's own skips it only for a part or a shared root, so anything unknown is checked.

#### Where a method acts

Three facts on each method say where a template can put something for it, such as its form, read
from its parameters and the aggregate's types. Spellbook only reads them; the pack's template
decides the place.

The examples are over a `Workout` whose entries and sets have ids of their own
(`Entry { id: EntryId, sets: Vec<Set>, … }`, `Set { id: SetId, … }`), unlike design §6.1's, whose
`log_set(entry: usize, …)` takes a position in `entries`.

| part | what it is | over that `Workout` |
|---|---|---|
| `acts_on` | the part whose id it takes, the deepest when it takes several (the last on a tie); empty when it takes none: it acts on the root | `log_set(entry: EntryId, reps)` is `Entry`; `remove_set(entry: EntryId, set: SetId)` is `Set`; `add_entry(exercise)` is empty |
| `counts` | the list its one position counts in, a field of `acts_on` (or of the root): the list named for the parameter (`set` or `sets` counts in `sets`, as does a parameter named after the list's item type); for a position of the root whose name names no list anywhere in the aggregate, the root's only list. Empty when it takes no position, two, or the list is not clear: a name that names none of the part's lists is not clear, so its form asks for the number | `move_up(position: usize)` is `entries`; `drop_set(entry: EntryId, set: usize)` is `sets`; `move_entry(entry: EntryId, to: usize)` is empty |
| `one_path` | a flag: its other part ids are of parts that hold the one it acts on, no part comes twice, the part is not held inside an enum's variant (a page draws a variant by its name only), and it takes at most one position, whose list is clear. A method that takes no id and no position is on one path too | yes for the first two rows' methods but `move_entry`; no for `swap_sets(first: SetId, second: SetId)`, `swap_entries(first: usize, second: usize)` and `remove_plate(plate: PlateId)` with `Plate` in `Load::Added { plates: Vec<Plate> }` |

A template places a form with them and each type's `id_path`. This line writes, for each type,
the methods whose form goes inside it:

```text
{= for t in root.types =}{= t.name =}:{= for m in root.methods =}{= if m.one_path and m.acts_on == t.name =} {= m.name =}{= end =}{= end =}
{= end =}
```

Over that `Workout` it writes `Workout:`, `Entry: log_set drop_set` and `Set: remove_set`. The
language file names the position type and spellbook reads the rest from the model's own
conventions, so a pack for another language uses the same facts with no change to spellbook. A
language whose file names no position type has no position parameter; its methods still have
`acts_on` and `one_path`.

A file writes each kind's import once with `used_kinds`. Over `Workout`, with `import` cells
`use time::Date;` for `date` and `""` for the others, this writes the one line `use time::Date;`:

```text
{= for k in root.used_kinds =}
{= if kinds[k.kind].import =}
{= kinds[k.kind].import =}
{= end =}
{= end =}
```

`used_kinds` comes in import order so a formatter that sorts imports finds nothing to move: with
`date`'s import `use time::Date;` and `float`'s `use crate::a::UserId;`, Workout's kinds come
`int`, `text` (empty imports, by key), then `float`, then `date`. The order is the byte order of
the text, so it differs from a formatter that sorts numbers by value (`a2` before `a10`) or puts
some paths first (`self::`, `super::`); keep import lines clear of both.

For Workout, `{= for p in root.constructor.params =}{= if p.kind =}{= p.name =}: {=
kinds[p.kind].rust =} {= end =}{= end =}` writes `performed_on: time::Date notes: String `, and
`{= for m in root.methods =}{= m.name =}{= for v in m.error_variants =} {= v.name =}{= end =};
{= end =}` writes `add_entry NoSuchEntry BadReps; log_set NoSuchEntry BadReps; edit; `. A record
written alone is refused like the model: ``{= root.constructor =}` (line 1): write
`root.constructor.name`: `root.constructor` is the constructor of `root``.

A loop walks a list of the record by its path, and a loop inside it walks a list of its item:

```text
{= for t in root.types =}
table {= t.name|snake =}{= if t.parent =} (in {= t.parent|snake =}){= end =}
{= for f in t.values =}  {= f.name =}: {= f.type =} ({= f.kind =})
{= end =}{= end =}
```

Over the design example's `Workout` that writes a table each for `Workout`, `Entry`, `Set`,
`Weight` and `Unit`. A path the record does not have is refused when the generator loads, naming
what it has: ``t.colour` (line 3): a type of `root` has depth, fields, form, many, name,
optional, owns, parent, parent_field, references, values, variants``; so are a part after a value
(``f.target` is text, it has no parts``), a loop over a value (``root.name` is not a list``), and
a list or a flag written as text: ``{= root.types =}` (line 1): `root.types` is a list; walk it
with `{= for … in root.types =}`` and ``{= t.many =}` (line 1): `t.many` is a flag; test it with
`{= if t.many =}``. A condition may test either.

A field's or a parameter's `kind` is a key of `model.toml`'s kinds table, so a template may look
its row up, as it does with a list item's part that `keys_of` checks:

```text
{= for f in root.values =}{= f.name =}: {= kinds[f.kind].sqlite =}
{= end =}
```

Over `Workout`, with a kinds table whose `sqlite` column says `TEXT` for `date` and `text`, that
writes `performed_on: TEXT` and `notes: TEXT`. Only `kind` is a key: ``{= kinds[f.name].rust =}`
(line 2): `f.name` is not a kind; look up the `kind` of a field or a column (`f.kind`, `c.kind`)`` is refused when the generator loads. An id,
an owned type or a reference has no kind (its `kind` is empty), so looking one up stops the plan:
``kinds[f.kind]` (line 2): `Workout.entries` has no kind: test `f.kind` first``. Loop over
`t.values`, or test `{= if f.kind =}` (or `{= if f.role == "value" =}`) before the lookup.

In the form, the root's menu labels each choice with its feature (`workouts · Workout`), takes
the aggregate whose file the editor shows when nothing is given, and carries what was read in the
chosen aggregate (the screen above, and its problems), or why the name gives none. In an editor,
the form, its menus and the plan all read the files as the editor has them, unsaved changes
included: a field just typed shows in the root's lines, and an unsaved new aggregate is on the
menu.

### Inputs over a root's lists

A step such as the pack's use cases writes one file per changing method the person ticks, a
file per lifecycle action once, some files only for some roots, and remembers what it was told.
Five keys say that, none of them about use cases:

```toml
[inputs.root]
type   = "enum"
one_of = "roots"
label  = "Root"

[inputs.writes]
type       = "enum"
choices    = ["any-signed-in", "read-only"]
default    = "any-signed-in"
label      = "Who may change it"
asked_when = { root_shared = "true" }   # asked only for a shared root
remember   = true                       # kept in the root's record: [choices.writes]

[inputs.methods]
type     = "picks"                      # tick boxes over a list of the root's model
of       = "root"                       # the root input before it
from     = "methods"                    # a list of the model whose items have a name
unless   = "edit"                       # never offer an item whose flag `edit` is set
made     = "src/features/{= root_feature =}/usecases/{= item|snake =}.rs"
remember = true                         # unticked items: [choices.methods] left_out
label    = "Methods"

[[edits]]
create    = "src/features/{= root_feature =}/usecases/find_{= root|snake =}.rs"
template  = "find.rs.dt"
on_exists = "skip"                      # a lifecycle file: written once, skipped after

[[edits]]
create     = "src/features/{= root_feature =}/usecases/create_{= root|snake =}.rs"
template   = "create.rs.dt"
on_exists  = "skip"
when_input = { writes = ["any-signed-in", ""], root_has_constructor = ["true"] }

[[edits]]
create   = "src/features/{= root_feature =}/usecases/{= item|snake =}.rs"
template = "method.rs.dt"
each     = "methods"                    # one file per ticked method
```

- **`type = "picks"`** offers each item of the list `from` names in the model of the root input
  `of` (`methods`, `fields`, `types`, … : any list whose items have a `name`). An item whose
  `made` file (a one-line template over the values and `item`, the item's name) exists is
  *made*: shown, never offered. An item whose flag `unless` names is set is never shown (`unless
  = "edit"` keeps the edit method out of the method use cases). Every other item is *new*, or
  *left out* when the root's record remembers it unticked. The value is a comma list of the
  ticked names; nobody giving one ticks every new item, so a left-out item stays unticked until
  someone ticks it. A name that is not offered stops the plan, naming the items: `methods:
  "rename" is not one of: add_entry, log_set`. In a one-line template the input is its comma
  text; in a template body it is the list of the ticked items' records, in the model's order
  (`{= for m in methods =}{= m.name =}{= end =}`). In the generator window, in Neovim and in VS
  Code, each item is a tick box with its state beside it; a made item is shown dimmed and cannot
  be ticked, and unticking every box gives `""`, which ticks nothing (the server joins the ticked
  names, so both editors send the same value).
- **`each = "<input>"`** on a `create` makes one file per ticked item of a picks input (or per
  item of a list input whose items have a `name`). While it is made, `item` is the item: its
  name in the path (`{= item|snake =}`), its record in the template (`{= item.name =}`, `{= for p
  in item.params =}`, `{= for v in item.error_variants =}`). `each` on an `insert` is refused when
  the generator loads, and so is `item` anywhere else.
- **`when_input = { … }`** on any edit makes it only when each named value is one of those
  listed: an input with fixed `choices` (`""` is an input not asked; an enum over a query is
  refused), or a root's fact (`root_shared`,
  `root_has_constructor`, `root_has_edit`, each `"true"` or `"false"`). A value that is not one
  of the input's choices is refused when the generator loads.
- **`asked_when = { root_shared = "true" }`** asks an input only when each named fact of a root
  input before it has that value. Otherwise the form leaves the input out and its value is `""`
  (what `when_input` tests as not asked). A value given for it anyway stops the plan: `writes is
  not asked here (it is asked when root_shared is true)`.
- **`remember = true`** keeps an input in the record of its root (a picks input's `of`, else the
  last root input before it): a plain input's value as `[choices.<input>] value`, which the next
  run takes as its default (the form says `from the record`); a picks input's unticked offered
  items as `[choices.<input>] left_out`. An input not asked is not remembered. Two generators
  with an input of the same name share it, so a later step opens with an earlier step's answer;
  the memory is keyed by the input's name alone, so give two picks inputs over different lists
  different names, or one overwrites the other's `left_out`.
- A picks input's `made` must be the path the `each` edit that walks it creates (refused at
  load otherwise: a different path would offer made items again). Ticking a made item stops:
  `methods: "log_set" is made already`. Two items that write one path (`log_set` and `logSet`
  both `…/log_set.txt`) stop the plan naming both, so neither passes as made.

**A hole named after its item.** In a template an `each` edit writes, a hole's name may hold
values, and so may any hole's instruction (filters, `if` and `for` too). They are filled before
the hole is read; inside a hole tag a bare `item` is the item's name, as in a path:

```text
{= ? refuse_{= item|snake =}: block | set up a saved {= root.name =} and the input for which {= item.name =} refuses with{= for v in item.error_variants =} {= v.name =}{= end =} =}
```

Over Workout's `log_set` that is the hole `refuse_log_set`, instruction `set up a saved Workout
and the input for which log_set refuses with NoSuchEntry BadReps`. `[holes.X]` names it as
written, quoted: `[holes."refuse_{= item|snake =}"] guide = "refusals"`. Values in a hole's name
in any other template are refused when the generator loads (`the hole `refuse_{= root|snake =}`
has values in its name: only a template an `each` edit writes may name a hole after its item`),
and so is a name or part the generator does not give. Once filled, a hole's name must be
letters, digits, `_` and `-` (`the hole name refuse_Result<(), WorkoutError> is not a name`), and
its instruction must stay plain: no quote, backslash, brace, new line, `$`, backtick, `*/` or
`-->` (a placeholder sits in a string or a comment). The holes of a file an `each` writes are
scoped to that file, however its path is written: the same name in another item's file, or in
any other file of the plan, is another hole. A hole inside `{= for =}` is still refused.

Over Workout (one person's, with `new`, `edit` and the methods `add_entry` and `log_set`), the
example asks only the root and the methods. Nothing given ticks `add_entry` and `log_set` and
writes `find_workout.rs`, `create_workout.rs`, `add_entry.rs` and `log_set.rs`; given `methods =
log_set`, the record keeps `left_out = ["add_entry"]`, and the next run offers `add_entry`
unticked and `log_set` as made. Over Exercise (shared, no constructor) it also asks `writes`, and
writes no create whatever the answer.

### Tables from the model

A pack that stores aggregates writes, in `model.toml`, how their tables are named and which
choices its rules make. Spellbook lays the tables out from the model by rule; the pack's
templates turn them into a migration and a repository. No SQL is in spellbook: a column's type is
a kind, and the pack's kinds table says what a kind is in SQL.

```toml
kinds = { table = "kinds", type = "rust", also = "accepts", suffix = "suffix" }

[tables]
table    = "{= name|snake|plural =}"          # a type's table: Set → sets
list     = "{= parent|snake =}_{= field =}"   # a list of plain values: Workout.tags → workout_tags
id       = "id"                               # every table's key column
parent   = "{= parent|snake =}_id"            # a child's link to its parent: entry_id
position = "position"                         # a child's place in its list
column   = "{= field =}{= suffix =}"          # exercise → exercise_id (the kind's suffix cell)
inline   = "{= field =}_{= part =}"           # an inlined value's columns: weight_value
tag      = "{= field|snake =}_kind"           # which variant an enum holds: load_kind
variant  = "{= variant|snake =}_{= part =}"   # a variant's column: Added.kg → added_kg
value    = "value"                            # the one column of a list of plain values
present  = "{= field =}_present"              # an optional value kept inline is there: spare_present
names    = "snake"                            # the filter a name you give must already be in
shown    = "sqlite"                           # the kinds column the screen shows (the kind's key without it)
kinds    = { id = "ref", position = "int", variant = "text", owner = "user", presence = "bool" }
judgement     = "inline"      # what a judgement point takes until someone chooses: inline or table
owner_on      = "root"        # which tables get the owner column: root or every
child_key     = "surrogate"   # the key of a type with no id of its own (the only one so far)
ordered_lists = true          # whether a list's table keeps each row's position
```

Every key is required but `shown`, `present` and `kinds.presence`; spellbook holds no default
of its own. `present` and `kinds.presence` go together: one without the other is refused
(`[tables] present needs its kind: write kinds = { …, presence = "…" }`), and a pack with
neither gets no presence column. Each name is a one-line
template over a fixed list of names, checked when `model.toml` is read: `[tables] table = "{=
colour =}": `colour` is not a name here; table may use name`. `tag` is given the holder's field for
an enum kept in its holder's table (`load`) and the enum type's own name for an enum in its own
table (`Load`), so filter it. `variant` names a variant's column of an enum with data from the
variant (`Added`) and the column's name inside it (`kg`); an inlined enum's columns then go
through `inline` too. `names` is a filter (`snake`, `kebab`, …) that a table or column name you
give must already be in. `kinds` names the rows of the kinds table the added columns take;
`suffix` in the top `kinds` names the kinds table's column a column name takes after its field
(`_id` for a `ref`, nothing for an `int`), required when `column` uses `suffix`. A choice outside
its words is refused with them: `[tables] owner_on = "all": write root or every`.

**The rules.** The root's table comes first, then each child's, parent before child:

- every table has its key, the type's own id when it has one (`Entry { id: EntryId }`), else a
  surrogate the code makes on each save;
- a child table has its parent column (pointing at the parent's table) and, when it holds a list
  and `ordered_lists` is on, a position;
- the root's table has the owner column when the root has an owner (every table, with
  `owner_on = "every"`); a shared root has none;
- a value is a column of its kind, nullable when the field is optional; a reference a column
  pointing at its root's table (from that root's record, else by `table`); a simple enum a column
  of the `variant` kind holding the variant's name;
- an owned list of a type in the file is a child table; a list of plain values (`Vec<String>`) a
  child table with one `value` column.

**Judgement points.** An owned single value (`weight: Weight`, plain or optional) and an enum
whose variants hold data are either inlined into the holder's table or given a table of their
own. Until someone chooses, a point takes the pack's `judgement` and is marked `default · not
reviewed`, with the other choice shown. Inlined, a value's fields are columns named by `inline`
(`weight_value`, `weight_unit`), all nullable when the value is optional. An optional struct
value kept inline (`spare: Option<Weight>`) also gets, first, a column named by `present` (from
`field`, the holder's field: `spare_present`) of the `presence` kind, role `presence`, which the
code sets whenever the value is there, so a value whose fields are all empty still reads back.
It is not nullable unless something holding the value may be absent (`extra_backup_present`
inside an optional `extra`), is renamed at `<value>#presence`
(`Workout.entries.sets.spare#presence=has_spare`), and is kept in the record like any column.
An enum needs none: its tag says whether one is there. An enum with data gets
its `tag` column and every variant's fields, all nullable (`load_added_kg`). A variant's field of
an owned type is a judgement point too (`Workout.entries.sets.load.Added.weight`): inlined, its
columns follow the variant's (`load_added_weight_value`). In its own table a value gets a key and
a parent column, and no position.

Over design §6.1's `Workout`, with no change, the tables screen shows:

```text
workouts   id ref, owner_id user → users, performed_on date, notes text optional
entries    id ref (surrogate), workout_id ref → workouts, position int, exercise_id ref → exercises
sets       id ref (surrogate), entry_id ref → entries, position int, reps int,
           weight_value float, weight_unit text
           weight: inline columns · default · not reviewed · alternative: own table
```

With `shown = "sqlite"` the kinds read `TEXT`, `INTEGER`, `REAL`: the words come from the kinds
table, never from spellbook.

**Addresses and changes.** Every row has an address from the model, so a change survives a
rename: a table is the path of fields from the root (`Workout.entries.sets`), a column its field's
path (`Workout.entries.sets.reps`, `Workout.entries.sets.weight.value`), a column the rules add its
table's address and `#id`, `#parent`, `#position`, `#owner`, `#value` or `#tag`. A table a
judgement gave is its field's path and `#table` (`Workout.entries.sets.weight#table`), so the
choice and the table's name are two changes; its columns keep the field's path
(`Workout.entries.sets.weight.value`), the same inline or in a table. The person's
changes are one line, a comma list of `address=value`:

| change | what it does |
|---|---|
| `Workout.entries=workout_entries` | renames a table; the columns pointing at it follow |
| `Workout.entries.sets.reps=repetitions` | renames a column |
| `Workout.entries.sets.weight=table` | chooses for a judgement point: `inline` or `table` |
| `Workout.entries.sets.weight#table=set_weights` | renames the table that choice gives (only while it is `table`) |

Kinds and nullability come from the model: change the code to change them. A name is in the
pack's `names` form (`Workout.entries=WorkoutEntries: a name is snake (workout_entries)`), used once among the aggregate's tables (and by no other aggregate's record) and once
among a table's columns. A change is refused with a sentence: `Workout.entries.sts: no row has
this address; the rows are …`, `Workout.entries.sets.weight=sideways: weight is inline columns or
its own table: write inline or table`, `Workout.entries=sets: Workout.entries.sets is already the
table sets; a table name is used once`. A reference to a root with no repository yet stops the
layout, naming the generator being planned: `Workout.entries.exercise refers to Exercise, which
has no repository yet: run persistence for Exercise first`.

Some shapes are not laid out yet, and stop the layout with a sentence naming the field
(`Workout.entries.load: a list of Load, an enum with data, is not laid out yet: hold a struct
holding it`):

- a list of an enum with data;
- a value with its own id inlined into its holder (`weight: Weight` where `Weight` has an id):
  give it its own table with `…=table`;
- a reference to a type of the same aggregate that is not its root (a reference to the aggregate's
  own root works);
- a field that was not understood (the sentence is the model's problem for it), and a reference
  that two features share (the sentence names them).

A reference to a root that is not written yet stops with `Workout.entries.exercise refers to
Exercise, which is not written yet: write Exercise first`. The same tables as a template reads
them are in [A tables input](#a-tables-input), a walkthrough from one `model.toml` to the screen
is [From a model to tables](#from-a-model-to-tables), and the window draws them as
[the tables](#the-spellbook-window).

Each row's status is worked out every time: `rule`; `default · not reviewed`; `chosen` (a
judgement picked, even the default); `renamed`; `from the record` (a change the aggregate's record
gave, not this form).

### A tables input

A generator that writes tables takes them as an input of type `tables`, over a root input
before it:

```toml
[inputs.root]
type   = "enum"
one_of = "roots"
label  = "Root"

[inputs.tables]
type  = "tables"
of    = "root"          # the root input whose aggregate it lays out
label = "Tables"
help  = "The tables the aggregate is kept in"
```

Its value is the changes, the comma list above, and empty means "as the rules and the record lay
them out": `spellbook new persistence --set root=Workout --set
tables="Workout.entries.sets.weight=table"`. The tables are laid out again on every plan: the
rules, then the changes the aggregate's record approved (while its shape is the model's), then
the changes given, which win address by address. A stale record is left aside, never a stop. A
record that does not read is left aside by the proposal (the form and `spellbook tables` show
the tables and say why), but the plan stops on it, naming the file and the reason, and writes
nothing: rewriting it would lose what it says of the other steps, so fix it or delete it. A change no row has, a bad name or a reference to a root with no
repository stops the plan with its sentence, and nothing is written. A change from the record that
no row takes any more (a column the pack's conventions no longer make, the name of a table whose
choice was put back) is not a stop: it is dropped and the tables are proposed again, and the form
and `spellbook tables` name what was dropped. The generator window, in Neovim and in VS Code,
shows the tables at [the tables](#the-spellbook-window): a rename, putting the proposed name back
and a judgement each become one `address=value` pair of the input's value, set by the server
(putting back a name the record renamed gives the proposed name as a pair, so it wins over the
record, and putting back twice is putting back once). An edit after which the tables would no
longer lay out (a name that is not snake_case or that another table has) is refused with its
sentence and not kept. The record is described under [The files it writes](#the-files-it-writes).

A tables input is checked when the generator loads: `of` must name a root input before it
(`[inputs.tables] of = "aggregate": no root input of that name comes before it (a tables input
lays out the aggregate a root input names)`), it cannot be `optional`, and `model.toml` must
have `[tables]` (`[inputs.tables] lays out tables, and model.toml has no [tables] (the conventions
that name tables and columns)`).

**In a one-line template** the input is its changes as text. A root input also gives its feature,
as `<input>_feature`, its file as `<input>_file` (from the project's root, with `/`) and whether it
is shared as `<input>_shared` (`true` or `false`): `create =
"migrations/{= timestamp =}_create_{= root_feature =}.sql"` writes `…_create_workouts.sql` for
`Workout`, and `root_file` is `src/features/workouts/domain/workout.rs`. **In a template body** it is the tables, parent first:

| part | what it is |
|---|---|
| `tables` | each table, the root's first (below) |
| `root_table` | the root table's name (`workouts`) |
| `shared` | a flag, set when the root has no owner |
| `has_parts` | a flag, set when there is more than the root's table (`Workout`: yes; a `Tag` with only values: no) |
| `has_lists` | a flag, set when a table holds a list (its `many` is set) |
| `used_kinds` | each column's kind once, each `{ kind }`, in the order of the root's `used_kinds` (by the kinds table's `import` text, then by key). The columns the rules add bring theirs: Workout's are `date`, `float`, `int` (reps, and a position), `ref` (the ids and parent columns), `text` and `user` (the owner's) |

A table has `name`, `address`, `type` (the model type a row holds, empty for a list of plain
values), `parent` and `parent_column` (empty for the root's), `position` (the name of its position
column, empty when it has none), the flag `many` (it holds a list), `depth` (`"0"` for the root's),
`path` (the tables from the root down to its parent, each `name`, `parent_column` and `position`,
so a template can join a grandchild to the root and order it by its parents' places without
recursion). `parent_column` and `position` are the columns' names as they stand, renamed or not,
`columns` and `inlined` (each value inlined into it: `field`, `address` (what a change to how it
is kept names, `Workout.entries.sets.load.Added.weight`), `type`, the flag `optional`, and
`within`, `variant`, `part` and `nullable`, below), and
`key`: its key column, a column like those in `columns` (`{= t.key.name =}` is `id`), every part
empty when the table has none. A table also says which field of its parent's type it holds:
`field` (that field's path, `entries`, `weight`, `tags`; empty for the root's), with `within`,
`variant`, `part` and `optional` as a column has them. A
column has `name`, `address`, `kind` (a key of the kinds table), the flag `nullable`, `role` (`id`,
`surrogate`, `parent`, `position`, `owner`, `value`, `reference`, `variant`, `tag` or `presence`), `field` (its
path inside the table's type: `reps`, `weight.value`; empty for a column the rules add),
`target` (the table a parent, reference or owner column points at), `target_column` (the key
column of that table, as renamed: the parent table's key for a parent column, the key the other
root's record approved for a reference, `Tag#id=tag_key` giving `tag_key`, else the `id`
convention's name, which is also what an owner column gets when no record lays out the owner's
table; empty for a column that points at no table), `core` (the type of the field
it holds as the code writes it, `ExerciseId` or `u32`; empty for a column the rules add) and
`refers_to` (the root a reference or owner column refers to, `Exercise`; empty for any other), so
a template can type a reference wherever it sits, an enum variant's included. The `value` column
of a list of plain values has the list's item type as its `core` (`String`, `Unit`, `u32`).

A column also says where its field sits, so a mapping between a root and its rows can match
columns to fields without taking `field` apart:

| part | what it is |
|---|---|
| `within` | the `field` of the innermost inlined value holding it, written as `t.inlined` writes it (`weight`, `load`, `extra.inner`); a tag or presence column has its value's. Empty for the table's own columns |
| `variant` | the enum variant its field is in (`Added`), for an inlined enum and for an enum in its own table; empty otherwise |
| `part` | the field's own name in its struct or variant (`reps`, `value`, `kg`); empty for a tag, a presence column, a list's `value` and a column the rules add (a type's own id and the root's owner keep theirs) |
| `optional` | a flag: the field itself is written optional. Unlike `nullable`, it does not count what holds the field |
| `under_variant` | a flag: the field is in an enum's variant, itself (its `variant` is set) or through any inlined value around it, so the column is empty in a row of another variant |

An inlined value says the same of itself: `within` (the value around it: `extra` for
`extra.inner`; empty at the top), `variant`, `part` (its own name, `inner`) and the flag
`nullable` (all its columns may be empty, because it, a value around it, or the variant holding
it may be absent).

A value a variant holds is laid out like any owned value: with `Load` as `Bodyweight` or
`Added { weight: Weight }`, the set's row gets `load_added_weight_value` and
`load_added_weight_unit`, both `nullable`, each with `within` `load.Added.weight` and
`under_variant` set; the inlined `weight` has `within` `load`, `variant` `Added` and `address`
`Workout.entries.sets.load.Added.weight`.

With a set holding `load: Load`, where `Load` is `Added { kg: f64 }` or
`Assisted { by: f64, note: Option<String> }`, the column `load_assisted_note` has `within` `load`,
`variant` `Assisted`, `part` `note`, and is `nullable` and `optional`; `load_added_kg` is
`nullable` (it is empty when the load is not `Added`) but not `optional`. A template walks the
columns of an inlined value by matching `within` to its `field`:

```text
{= for p in t.inlined =}{= p.field =}:{= for c in t.columns =}{= if c.within == p.field =} {= c.part =}{= end =}{= end =}{= end =}
```

writes `weight: value unit` for Workout's sets.

A migration-like loop:

```text
{= for t in tables.tables =}CREATE TABLE {= t.name =} (
{= for c in t.columns =}  {= c.name =} {= kinds[c.kind].sqlite =}{= if c.nullable =}{= else =} NOT NULL{= end =}{= if c.target =} REFERENCES {= c.target =}({= c.target_column =}){= end =}{= if loop.last =}{= else =},{= end =}
{= end =});
{= end =}
```

A path the tables do not have is refused when the generator loads: ``t.colour` (line 2): a table
of `tables` has address, columns, depth, field, inlined, key, many, name, optional, parent, parent_column, part, path, position, type, variant, within``,
and only `kind` is a key of the kinds table (``c.name` is not a kind``).

**`spellbook tables`.** The same tables on the command line, as the first generator with a
tables input lays them out (the record's changes, then `--set`'s):

```
spellbook tables Workout                                            the screen and the record's line
spellbook tables Workout --set tables=Workout.entries.sets.weight=table
spellbook tables Workout --json                                     the tables as a template reads them
```

```text
workouts   id ref, owner_id user → users, performed_on date, notes text optional
entries    id ref (surrogate), workout_id ref → workouts, position int, exercise_id ref → exercises
sets       id ref (surrogate), entry_id ref → entries, position int, reps int,
           weight_value float, weight_unit text
           weight: inline columns · default · not reviewed · alternative: own table

record: .sorcerer/spellbook/records/workouts.workout.toml · none yet
```

The last line says `current` when the record seeded the tables, and for a stale or broken one
why it was left aside (`stale · record from an earlier shape (Set gained rpe): the tables are
proposed afresh`). A stop prints its sentence and exits 1; a project where no generator lays out
tables (no tables input, or no `model.toml` or `[tables]`, which such a generator needs) exits 2.
A pack's CI can run it over each aggregate to see every choice still `not reviewed`.

**The plan writes the record.** A generator with a root input plans one more file, the
aggregate's record (below, under "The files it writes"), listed like any other
(`+ .sorcerer/spellbook/records/workouts.workout.toml`, or `~` when it is there). It is rewritten
whole: this step's `[steps.<generator>]` (its time and the files it creates), the
approved tables with the shape now when the generator has a tables input (else the tables it
had, with the shape they were approved for), and the other
steps as they were. A record that does not read stops the plan instead (`….workout.toml: unknown
field `colour`, …: fix it or delete it (a step rewrites the record whole, and would lose what it
says of the other steps)`). It is the one file a plan writes in `.sorcerer/`; the fences still
hold for it, so a `[model] not_evidence` entry that covers it refuses it, and a records folder
that is a link (out of the project, onto `.sorcerer/state/`, or anywhere else) is refused. A refused record is
found before anything is written, so the step writes nothing. The record is written last, so
when a new file is refused (it appeared after the plan), the record stays as it was. It holds no
units for scry and is never a region.

### From a model to tables

This walks the `persistence` generator of the Rust web pack over its `TodoList` aggregate, to show
where each word on the screen comes from. Spellbook holds no table convention of its own: every
name and every rule choice is a line of the pack's `model.toml`.

The aggregate is plain Rust: `TodoList` has `id: TodoListId`, `owner: UserId`, `title`,
`due_on: Option<Date>`, `tag: TagId` and `items: Vec<Item>`; an `Item` has a `text`, a `done`, an
`estimate: Option<Estimate>` (`amount`, `unit`, `category: TagId`) and `steps: Vec<Step>`. The
pack's `model.toml` says how it is read (`roots`, `id`, `reference`, `owner`, as above) and, in its
`[tables]` section, how it is stored:

```toml
[tables]
table    = "{= name|snake|plural =}"
parent   = "{= parent|snake =}_id"
position = "position"
column   = "{= field =}{= suffix =}"
inline   = "{= field =}_{= part =}"
shown    = "sqlite"
judgement     = "inline"
owner_on      = "root"
child_key     = "surrogate"
ordered_lists = true
# … list, id, tag, variant, value, names and kinds as in "Tables from the model"
```

`spellbook tables TodoList` lays the model out by those lines:

```text
todo_lists   id TEXT, owner_id TEXT → users, title TEXT, due_on TEXT optional, tag_id TEXT → tags
items        id TEXT, todo_list_id TEXT → todo_lists, position INTEGER, text TEXT, done INTEGER,
             estimate_amount INTEGER optional, estimate_unit TEXT optional, estimate_category_id TEXT optional → tags
             estimate: inline columns · default · not reviewed · alternative: own table
steps        id TEXT (surrogate), item_id TEXT → items, position INTEGER, text TEXT

record: .sorcerer/spellbook/records/todos.todo_list.toml · none yet
```

Read it back to the file:

- `todo_lists`, `items` and `steps` are `table` over each type's name (`TodoList`, `Item`,
  `Step`), snake and plural. `todo_list_id` and `item_id` are `parent` over the type that holds
  the table. `tag_id` is `column`: the field `tag` and the suffix `_id` that the kinds table gives a
  `ref`.
- `estimate_amount` is `inline`: the field `estimate` and the part `amount`.
- `TEXT` and `INTEGER` are the `sqlite` cell of each kind, because `shown = "sqlite"`; without
  `shown` the screen would say `ref` and `int`.
- `position` is there because `ordered_lists = true`, and only on the tables that hold a list.
  `owner_id` is on the root only because `owner_on = "root"`. `steps` has a `(surrogate)` key
  because `child_key = "surrogate"` and a `Step` has no id of its own.
- `estimate` is a judgement point, and takes `inline` because `judgement = "inline"`.

Change one line and the same model lays out differently. With `owner_on = "every"`,
`judgement = "table"` and `ordered_lists = false` in the pack's `model.toml`, and nothing else
changed:

```text
todo_lists   id TEXT, owner_id TEXT → users, title TEXT, due_on TEXT optional, tag_id TEXT → tags
items        id TEXT, todo_list_id TEXT → todo_lists, owner_id TEXT → users, text TEXT, done INTEGER
estimates    id TEXT (surrogate), item_id TEXT → items, owner_id TEXT → users, amount INTEGER, unit TEXT, category_id TEXT → tags
             estimate: own table · default · not reviewed · alternative: inline columns
steps        id TEXT (surrogate), item_id TEXT → items, owner_id TEXT → users, text TEXT
```

A word a pack's `model.toml` cannot give is refused when it loads, not guessed: `[tables]
child_key = "composite": write surrogate` makes every generator that lays out tables fail to
load, and `spellbook tables` exits 2 saying which.

The person then reviews the proposal, in the window or on the command line, by address:

```
spellbook tables TodoList --set tables="TodoList.items.estimate=table,TodoList.items=entries"
```

```text
todo_lists   id TEXT, owner_id TEXT → users, title TEXT, due_on TEXT optional, tag_id TEXT → tags
entries      id TEXT, todo_list_id TEXT → todo_lists, position INTEGER, text TEXT, done INTEGER
             table name: renamed
estimates    id TEXT (surrogate), item_id TEXT → entries, amount INTEGER, unit TEXT, category_id TEXT → tags
             estimate: own table · chosen
steps        id TEXT (surrogate), item_id TEXT → entries, position INTEGER, text TEXT
```

The pick of `table` moved the estimate's columns out of `items` into `estimates`, and the renamed
table's name followed into the columns that point at it. `spellbook new persistence --set
root=TodoList --set tables="…"` then plans the migration, the repository and the aggregate's
record. The pack's templates loop over the same tables (see [A tables input](#a-tables-input));
the record keeps the two changes for the next run, while the model's shape stays the same.

## Sequences

A pack takes a root through several generators in order: the domain model, its storage, its use
cases, its pages. A **sequence** names those steps, and spellbook works out where each root
stands from the project itself, every time it is asked. It is a file under
`.sorcerer/spellbook/sequences/`, one per sequence, named for its id:

```toml
# .sorcerer/spellbook/sequences/aggregate.toml
name    = "Aggregate"
summary = "From a domain model to pages: storage, use cases, routes"
over    = "roots"     # what it walks over: the aggregates model.toml finds
input   = "root"      # the input each step's generator takes the root by
start   = "aggregate-root"   # the generator that makes a new root (not a step)

[[steps]]
name    = "Domain model"
id      = "domain-model"     # no generator: you do this step by hand
done    = { exists = ["{= root_file =}", "src/features/{= root_feature =}/domain/{= root|snake =}_test.rs"] }
check   = ["cargo", "test", "--lib", "features::{= root_feature =}::domain::{= root|snake =}::"]
timeout = 600

[[steps]]
name      = "Persistence"
generator = "persistence"
done      = { exists = ["src/features/{= root_feature =}/ports/{= root|snake =}_repo.rs"], holes = "none" }
```

| key | what it is |
|---|---|
| `name`, `summary` | what the checklist and `spellbook steps` show |
| `over` | only `"roots"` is known: the aggregates `spellbook model` lists |
| `input` | the input every step's generator takes the root by; a generator without it is refused |
| `start` | optional: the generator that makes a new root. The status offers it (`n` in Neovim); it is not a step |
| `[[steps]] name` | the step's name in the checklist |
| `[[steps]] generator` | the generator that takes the step; one generator is one step only |
| `[[steps]] id` | instead of `generator`: a step **done by hand** (letters, digits, `-` and `_`). spellbook looks only at its `done.exists` files and runs its `check`; its id keys the check in the record. A sequence needs at least one step with a generator: it reads `model.toml` through it |
| `[[steps]] done.exists` | the files the step makes, at least one; templates over the root's pairs |
| `[[steps]] done.holes` | `"none"`: a hole open in the step's files keeps it from done (the only value) |
| `[[steps]] done.picks` | a picks input of the step's generator (see [Inputs over a root's lists](#inputs-over-a-roots-lists)): each of its items that is new (offered, neither made nor left out) keeps the step from done |
| `[[steps]] check` | the command that checks the step, an array with one argument each (no shell): `["make", "test-{= root_feature =}"]`. On Windows a program is found only as an `.exe`: write `npm.cmd`, not `npm`, or call a script |
| `[[steps]] timeout` | seconds the check may run, required with `check` (there is no default) |

Every template sees only the root's pairs: `root` (its name), `root_feature`, `root_file`,
`root_shared`, `root_has_constructor` and `root_has_edit` (each `true` or `false`), with the usual filters (`{= root|snake =}`). The file is read
strictly when it is used, and each mistake is named with the file and the key:

| written | refused with |
|---|---|
| a key it does not know | `.sorcerer/spellbook/sequences/aggregate.toml: unknown field `colour`, …` |
| `over = "tables"` | `over = "tables": only "roots" is known` |
| a generator the project lacks | `[[steps]] 2 (Persistence): the project has no generator `persistance`` |
| a generator without the input | `[[steps]] 1 (Domain model): generator `aggregate` has no input `root` (the sequence's input)` |
| a step with neither `generator` nor `id` | `[[steps]] 1 (Domain model): a step names its generator, or, done by hand, its id (id = "domain-model")` |
| a step with both | `[[steps]] 1 (…): a step names its generator or its id, not both (a generator's name is its key)` |
| the same generator (or id) twice | `[[steps]] 3 (…): `persistence` is already step 2 (a step's generator, or the id of a step done by hand, is one step: it keys the record's [checks])` |
| `start` naming a generator the project lacks | `start = "aggregate-rot": the project has no generator `aggregate-rot`` |
| another name in a template | `[[steps]] 1 (…): done.exists: `dir` in `{= dir =}/x.rs` is not a name a sequence's template may use (they are: root, root_feature, root_file, root_shared, root_has_constructor, root_has_edit)` |
| `exists = ["../x.rs"]` or an absolute path | `done.exists: `../x.rs` leads out of the project: write a path from the project's root` |
| `holes = "some"` | `done.holes = "some": the only value is "none"` |
| `picks = "writes"` (not a picks input) | `done.picks = "writes": generator `usecases` has no picks input of that name` |
| `check = "make test"` | `check is the command as an array, one argument each, no shell: check = ["make", "test"]` |
| `check` without `timeout` | `a check needs timeout, in seconds: spellbook has no default for it` |

**A step's status** comes from the project, in order:

- a step whose step before is not done **waits**, and says for which (`waits for step 1`);
- otherwise it is **not started** when none of its `exists` files is there;
- otherwise it is **partial**, with each reason on its own line: `missing <path>`; with
  `holes = "none"`, `<n> holes open in <path>` for each file it covers (its `exists` files, the
  files the record says its generator wrote, and the aggregate's own file) and for each file
  where its generator left a hole for this root (`holes.json` says which generation left each
  hole, and the generations say for which root; a hole whose generation is not known counts);
  with `done.picks`, `<item> new` for each item of that input that is neither made nor left out
  (`log_set new`), worked out as the form works out its tick boxes; and, for a step with a check, `check not run`, `check failed <at>` or `files changed since the
  check: <file> (…)`;
- otherwise it is **done**. A step with no `check` is done without one.

**A check** is the pack's own command for a step (`make test-workouts`), run in the project's root
for one root, its templates filled. It runs only when every `exists` file is there and no hole is
open in the files it covers (it would only fail on the placeholders): otherwise it waits
(`check waits: 2 holes open in …`). It is stopped at its `timeout`, with every program it started,
and that counts as a failure (`stopped after 600 s`). When it ends, any program it left running
(a database or a server its tests started) is stopped too, and so is every check still running
when the editor quits. Its result goes into the root's record (`[checks.<sequence>.<key>]`, the
key being the step's generator or, for a step done by hand, its id; below) with the command that ran and a fingerprint of the files it covered; a record that does
not read stops the check and is left as it is. Whatever was written to the record while the
check ran (a step applied meanwhile) stays: the check puts its result into the record as it is
when it ends. When a covered file changes while the check runs (a formatter, a save), nothing is
kept: `files changed while the check ran (…): run it again`.

The checklist counts a result only for the same command in the same sequence, and only while
the covered files are unchanged: edit one and the step names it, and says where it differs.
Several files are separated by `; `, each by its name, or its path when two share a name:

- `files changed since the check: workout_test.rs (changed on disk)`: the file was saved (or
  written by a tool) since the check. Run the check again.
- `files changed since the check: workout.rs (your open buffer differs from the file on disk)`:
  only the editor's text differs; the disk still holds what the check ran over, and `spellbook
  steps` on the command line says the check passed. A check runs over the disk, so running it
  before you save does not help: save the file and run the check again.
- `files changed since the check: workout.rs (changed on disk; your open buffer still has the
  checked text: reload it)`: a tool wrote the file and the editor did not reload it. The check
  does not count, in the editor or on the command line: reload the file and run the check again.
- `… workout_repo.rs (new since the check)` and `… sqlite_workout_repo.rs (no longer covered by
  the check)`: the step's files changed (its generator ran again and wrote other files). Run
  the check again.
- `files changed since the check (run the check again to see which)`: spellbook cannot say which
  file; a record from before it kept each file's fingerprint (0.11) reads so.

A check counts only while both the editor's text and the disk are as it saw them.

Change the step's `check` (or update the pack) and it reads `check not run`. Only the covered
files are watched: a change elsewhere that the check also depends on (`Cargo.toml`, shared code,
another step's migrations) leaves a passed check standing, so run the checks again after such a
change.

A check runs the project's code, so the editor's server runs one only in a project on your
trust list, trusted with its check commands as they are now: `spellbook trust` lists each step's
`check` by sequence file and step, with each template part written `<name>` (it is filled in for
the root you check), and remembers a digest of the commands beside the root:

```text
trusted: /home/me/sisyphus
the editor may now run these checks (each <name> is filled in for the root you check):
  .sorcerer/spellbook/sequences/aggregate.toml
    step 1 (Aggregate)    cargo test --lib features::<root_feature>::domain::<root>::
    step 2 (Persistence)  make test-<root_feature>
```

A step with no name shows as `step 2`. Settings of the config that run code (a provider's
`runner` or `url`, a grammar) come first, as `key = value` lines under `settings that run code:`.

A `git pull` or a pack update that changes a check command makes the editor ask again
(`check not run: trust this project …`), and `spellbook doctor` says `the check commands changed
since "spellbook trust"`. The command line always may: typing the command is the consent.

The record (below) never says a step is done: delete it and the checklist shows the same files
and holes, with every check `not run`.

**On the command line**, `spellbook steps` lists the sequences (`aggregate   Aggregate   From a
domain model to pages…`, and a broken one with why it does not load).
`spellbook steps aggregate --set root=Workout` prints the checklist above. Without `--set
root=` it prints the first root's (in the order `model.toml` finds them), then the roots to pick
from (`roots (pick one with --set root=NAME):` and a line `workouts · Workout` each). `--check` first runs
the check of every step whose files are there with no hole open (a step that waits says why on
the error stream), keeps each result in the record, prints the checklist, and under it the last
lines of each check that failed (`step 2 (Persistence) failed; its last lines:`). `--json`
prints what the editor's server replies (`spellbook.steps`). The exit code is 0 when printed, 1
when a check ran and failed (or its result could not be kept), 2 for an unknown sequence or root.

**The status** is where you see your steps. `spellbook status [ROOT] [--json]` prints the
status of one root: its steps in every sequence (a sequence is one flow of steps; with one
sequence only its steps show), the holes that hold each step back listed under it, and then
every other root with its progress:

```
workouts · Workout   2 of 4 steps done

  ✔ 1  Domain model      workout.rs · workout_test.rs
  ✔ 2  Persistence       workout_repo.rs · workout_rows.rs
  ◐ 3  Use cases         find_workout.rs · list_workouts.rs
         check not run
         refuse_log_set  log_set_workout_test.rs:219
  ○ 4  Routes and pages
         waits for step 3

◐ workouts · Routine  0 of 4 · step 1: check not run
✔ workouts · Exercise  done
```

With no root named it shows the root you worked on last (the latest time among its record's
steps and checks), else the first root not done. When every step is done the head line says so:
`All 4 steps are done and checked: nothing left to do for Exercise.` A step that lays out the
root's tables (its generator has a tables input) reads `the model changed since its tables were
approved (Set gained rpe): run Persistence again` while the model has changed since you approved
them: storage follows the approved tables until you run that step again. (In 0.14 that run stops
on a stored root; see [the status buffer](#the-status-buffer).) With no root at all it
says so (`the project has no aggregates yet: …`). `--json` prints what the editor's server
replies (`spellbook.status`, below). When something about the root as a whole is wrong (its
record does not read, a sequence does not load) a line `problem: …` follows the head. Asking
writes nothing. The exit code is 0 when printed, 1 when printed with a problem, 2 for an unknown
root.

**In the editor**, the server's `spellbook.status [root, file]` (each a string or null) answers
the status: the root named, else the root `file` belongs to (its own file, a file its record
says a step wrote, or a step's `exists` file for it; of several, the one worked on last), else
the root worked on last. Each step
carries its `key`, its `generator` (null for a step done by hand), its notes (without the `holes
open` lines: the holes are listed one by one, each with its file, line, columns and a line to
draw) and what Enter does on it: open the generator's form with the root given, open the
first file of a step done by hand, or only say a sentence (a done step, one that waits). `roots`
lists every root (not done and worked on first, latest first; then not done; then done), and
`start` the generator that makes a new one. Each status of a root also carries `next`, the
sentence of "The next step, above the root" below and what doing it means (`{ text, do }`);
it is null when the root has no step. The generator picker no longer lists sequences.
An apply asked with `{ "open_first_hole": false }` after the plan's id opens no file, so the
status keeps the focus. The server's `spellbook.steps` gives one sequence's checklist, every line of text built on the server; its `trusted`
says whether the editor may run checks, and its `roots` (`[{name, feature}]`, in the order
`model.toml` finds them) feed the window's root picker. Asked with no root, it answers for the
first. `spellbook.check` runs one step's check on a thread, only in a project on your trust
list (otherwise it answers `spellbook: this project is not trusted; run "spellbook trust" in
it`), one check per root at a time (`a check for Workout is running already: wait for it to
end`), and answers the checklist again with the failed check's last lines. The checklist, as `spellbook steps` prints it:

```
Aggregate   workouts · Workout

  ✔ 1  Domain model  workout.rs
  ◐ 2  Persistence   workout_repo.rs
         1 hole open in src/features/workouts/adapters/sqlite_workout_repo.rs
```

### The next step, above the root

You do not have to know that a sequence exists, or open the status, to see where a root stands.
In the file of an aggregate, spellbook says it on the line of the root's type, as a code lens (a
line of small text the editor draws on that line). For `Workout` in the `Aggregate` sequence
of four steps:

```
Aggregate: 1 of 4 done · next: Persistence
pub struct Workout {
```

Next to it is a second, quiet lens, `steps`, which shows the root's status. Every sentence comes
from spellbook and from the names in your sequence file (its `name`, each step's `name`), and
nothing about it costs anything: no model is asked and nothing is written. The lens is about the
first step that is not done, and says one of these:

| the lens says | when | clicking it |
|---|---|---|
| `Aggregate: step 1 of 4 · next: Domain model` | no step is done and its files are not there yet | opens the step's form with the root filled in |
| `Aggregate: step 1 of 4 · Domain model: missing workout_test.rs` | some of the step's files are there | opens the step's form, or a file you write by hand |
| `Aggregate: 1 of 4 done · next: Persistence` | the steps before it are done | opens the form of Persistence with `Workout` already chosen (only the root is filled in; nothing else is) |
| `Aggregate: 2 of 4 done · Service: 2 holes open` | the step's files are there with holes in them | opens the first hole |
| `Aggregate: 2 of 4 done · Service: Verbs new` | an item of the step's picks was added to the model and is neither made nor left out | opens the step's form |
| `Aggregate: 1 of 4 done · Persistence: the model changed, run it again` | the tables of the step were approved for the model as it was | opens the step's form |
| `Aggregate: 1 of 4 done · Persistence: run the check` | files and holes are done and the check has not run for them | runs the check |
| `Aggregate: 1 of 4 done · Persistence: the check failed, run it again` | the last check failed for the files as they are | runs the check again |
| `Aggregate: 1 of 4 done · Persistence: run "spellbook trust" to check` | the project is not trusted with its checks | says the sentence `the checks run only in a trusted project: run "spellbook trust" in it`; nothing runs |
| `Aggregate: checking…` | a check of this root is running | says that a check of this root is running already, and starts nothing |
| `Aggregate: done` | every step of every sequence is done | shows the status |

With two sequences the sentence is about the first one that has a step left, and `done` names
both (`Aggregate, Billing: done`). The lens asks the status when you click it, not when it was
drawn, so a click after more edits never does an old action. The second lens, `steps`, always
shows the status.

A file gets the lens as soon as `model.toml` reads it as one root: nothing has to "start" the
sequence, and a root written by hand has it too. While you type and the file does not read, or
reads as two roots, there is no lens and no error; it comes back when the file reads again.
Two features that share a root name (`Exercise` in `catalog` and in `exercises`) each get the
lens of their own root. No lens is shown in a project spellbook may not run in (one not on your trust list, or with spellbook turned off). A project that is trusted but whose checks are not (the `run "spellbook trust" to check` row) still has its lens. A file whose root the project as a whole does not accept (the same root in two files of one feature) has no lens, and the lightbulb offers no step for another root there.

The editor redraws its lenses after a save, after a plan is applied, and when a check starts and
ends (an editor that does not say it can take that request is never sent it, and draws them as
it likes). The lens is drawn in Neovim once sorcerer.nvim 0.17 turns lenses on; VS Code draws
what the server offers by itself, and clicking one needs the 0.17 extension. Until then the
server answers the click itself (`spellbook.next`): for a form it shows the command line to run
(`run spellbook new persistence --set root=Workout`), for a file or a hole it opens it, for a
check it runs it as the status's check does (and only in a trusted project), and otherwise it says
the sentence.

**The lightbulb knows the sequence.** When you open the menu in a file of an aggregate (`ctrl+.`,
`<leader>ca`), it lists the next step first, with the lens's own sentence (when that is a form,
it opens the form, so an older sorcerer.nvim keeps its window), then `Spellbook: what I read in Workout`, then the other
steps with where they stand, then the generators that belong to no sequence:

```
Aggregate: 1 of 4 done · next: Persistence
Spellbook: what I read in Workout
Aggregate: Domain model for Workout (step 1 of 4) · done
Aggregate: Service for Workout (step 3 of 4) · waits for step 2
Spellbook: Verbs for Workout
```

The step the first line opens is not listed twice. The editor also asks for the menu on its own
whenever the cursor moves (VS Code's lightbulb); then it lists only `Spellbook: what I read in
Workout` and one plain line for each generator that takes a root, without the sequence, because
working out where every root stands costs more than a cursor move should. Open the menu to see
it. When no status can be made for the file, the plain lines are all you get.

**A start says it is one.** A generator that starts a sequence, or is one of its steps, says so
where you meet it. In `spellbook list` it follows the id (`aggregate-root · starts Aggregate (4
steps)`, `persistence · Aggregate step 2`; the server sends the same words with the generator list, as `in_sequence`). Its plan
begins with a note, `This starts Aggregate: 4 steps. After this: Domain model, then Persistence.`
(the command line prints it; the editors draw plan notes with the 0.17 plugin and extension),
and after you apply it and a file it wrote reads as a root, spellbook says `Workout starts
Aggregate (4 steps). Next: Domain model.` (`spellbook new` prints it, the editor shows it as a
message). A start whose file does not read as a root yet, or a fix, says nothing.

## Holes and who fills them

A hole that no `[holes.X]` fills becomes a **placeholder**: the code its kind gives in the
language of the file it lands in (the language's `[holes]` table, see
[Adding a language](adding-a-language.md)). Python's:

| kind | placeholder |
|---|---|
| `ident` | `todo_field` |
| `type` | `object` |
| `expr` | `None  # hole value: what it returns` (only where the hole ends its line) |
| `block` | `raise NotImplementedError("hole handle: its first case, …")` |

Rust's `type` is `()`, and its `expr` and `block` are `todo!("hole handle: …")`. SQL's `stmt` is
`SELECT 'hole schema: …';` and its `expr` `NULL /* hole … */`; HTML's `block` is the comment
`<!-- hole body: … -->` (an askama page is HTML to spellbook). Every placeholder parses, so the
generated file parses, and the test the generator wrote runs and fails red until the holes are
filled. `spellbook doctor` lists every language's kinds.

A hole's kind is checked against the generator's `language` when the generator loads, and its
placeholder comes from the language of the file it lands in: a Rust generator that writes a `.sql`
migration uses `stmt` (Rust has the kind) and gets SQL's placeholder.

**A guide.** Some holes need more than one line of instruction: how to map a type to rows, how
to lay a page out. A hole may name a guide, a Markdown file beside the generator's templates:

```toml
# .sorcerer/spellbook/generators/persistence/generator.toml
[holes.to_rows]
guide = "mapping"          # guidance/mapping.md, beside this file
```

The guide must be there when the generator loads (`[holes.to_rows] guide = "mapping": no
guidance/mapping.md beside generator.toml`), and a derived hole takes none. The placeholder ends
its instruction with the guide's path from the project's root, so whoever fills the hole finds
it from the hole's own line:

```rust
todo!("hole to_rows: the rows of one Workout, children in order (guide: .sorcerer/spellbook/generators/persistence/guidance/mapping.md)")
```

`spellbook holes` shows the guide under the hole, `--json` as its `guide`, and conjure sends the
file whole with that hole (see [Conjure](conjure.md#what-conjure-reads)). Where the knowledge goes,
in order of preference: a table (`tables.toml`) where the answer is fixed; a guide where judgement
is needed; a test as the judge. A guide that keeps growing is a hint that a convention in the
code would serve better.

Who fills them: you, by hand; an agent such as Claude Code, which reads `spellbook new --json`
or `spellbook holes --json` and finds every hole with its file, line and instruction; or conjure
in the editor. Conjure checks its fill against the project's rules before it lands, so a hole a fix
left (`port_call: the same as std::fs::write(…) through self.clock`) is not filled by putting the
forbidden code back.

## `spellbook new`

```
$ spellbook new command --set command=cancel_table
command (2 files, 3 holes)
  = src/bistro/booking/commands/__init__.py            (exists, skipped)
  + src/bistro/booking/commands/cancel_table.py        (30 lines)
  + src/bistro/booking/commands/cancel_table__test.py  (12 lines)
holes:
  field   src/bistro/booking/commands/cancel_table.py:10  ident  its first input
  type    src/bistro/booking/commands/cancel_table.py:10  type   that input's type
  handle  src/bistro/booking/commands/cancel_table.py:30  block  its first case, from the test file beside it
(filled from the inputs: purpose "Cancel table.", failure "NotFound", value "None")
```

`app` and `service` were not asked: each query found one choice (an input's `default` comes before
its only choice, and an enum with `allow_new` never takes its only choice unasked). An input that
is not given (or is given empty, `--set service=`) and that the project does not decide stops with its label (its
prompt when it has none) and its choices, and exits 2. An optional input given empty stays empty,
over its default or its only choice:

```
$ spellbook new command --set command=cancel_table
spellbook: The service it belongs to is missing
  give it with --set service=VALUE (booking, kitchen)
```

A tables input that stops on something no value of it can mend (a reference to a root with no
repository yet, a model the rules cannot lay out) prints only its sentence, which says what to do
(`run persistence for Exercise first`), and no `give it with` line.

An enum whose search finds no file at all stops with the glob it looked for, and says how to get
one. When a generator in the project creates a file the search would find, it is named, with the
inputs you already gave that it takes; when none does, you are told to create one first:

```
$ spellbook new usecase --set feature=progress --set usecase=best_set_per_session
spellbook: port: nothing matches src/features/progress/ports/*.rs
  make one first: spellbook new model --set feature=progress or spellbook new port --set feature=progress
```

A generator is named only when a path it creates, with those inputs filled in, could be one the
search finds: `feature` writes `src/features/progress/ports/mod.rs`, which the search leaves out,
so it is not named, and neither is a generator whose files are `.html`. The match is by the
shape of the paths, so the generator named is the likely one, not a promise. Without one: `no
generator in this project writes there: create one first`. `spellbook fix` stops the same way.

`--plan` prints the same and each file's text, and writes nothing. `--json` prints
`{ "plan", "applied", "written", "skipped", "holes" }` (a stop prints `{ "stop", "input",
"choices" }`).

Before anything is written, the whole generation is planned and checked: every path stays
inside the project (no `..` out, no absolute path) and off the fences (`.env` files,
`.sorcerer/state/`, `.git/`, `[model] not_evidence`); an existing file stops the plan unless its edit
says `skip`; and every new file a language covers is parsed, so a template mistake names the
template and the line instead of landing broken code. Writing then refuses again any file that
appeared since the plan, and any path a link leads out of the project.

A generator writes the files it creates and the lines its inserts name, and then every owned region
is refreshed in the same plan: a new Rust module's `pub mod` line is the region's, not the
generator's (`~ src/booking/commands/mod.rs (region modules: +1 −0)`). A region not set up is a note
after the holes, after the generator's own `[notes] after` lines.

## Starting from nothing, or from a pack

A generator runs in an empty folder: every language sorcerer ships is one of the project's
languages, so a Rust generator that creates `Cargo.toml` and `src/main.rs` needs no `.rs` file to be
there first. `corpus/spellbook/starter/` is such a project: an `app` generator (a manifest, a main,
a copied script and font, and through `[[uses]]` the first migration), `migration` (named by
`{= timestamp =}`, its SQL a `stmt` hole) and `page` (an askama page with an HTML `block` hole).

A **pack** is a repository whose `.sorcerer/` holds generators, rules, regions and config made for
a stack. `spellbook init --pack` copies it into the project once:

```
$ spellbook init --pack https://github.com/sorcererdev/pack-rust-web@v0.1.0
pack rust-web at 1a2b3c4d5e6f: 31 files copied into .sorcerer/
  = .sorcerer/config.toml  (the project's own, kept)
  + .sorcerer/pack.toml  (where the pack came from)
next: spellbook list
```

- The address is a git URL or a path to a local repository, then `@` and a tag, branch or commit;
  no `@` takes the default branch (fetched shallow). The `@` of `git@github.com:org/pack.git` is
  part of the address.
- It runs `git` (nothing else), so `git` must be on the PATH; a repository that asks for a password
  fails rather than waiting.
- Every file of the pack's `.sorcerer/` is copied but its `state/`; a file the project has already
  (its own `config.toml`, say) is kept and named. A pack holding a link is refused.
- Files arrive byte for byte as the pack committed them: git's `core.autocrlf` is off for the
  clone, so a Windows checkout does not turn them CRLF.
- A project that has `.sorcerer/spellbook/` already is refused (exit 2) before anything is fetched:
  a pack is laid into a project without conventions of its own, not over them. To take a newer
  revision of the pack a project already took, update it (below).
- `.sorcerer/pack.toml` records `name` (the pack's own `pack.toml` `name` at its root, else the
  repository's folder name), `repo` (as you gave it) and `rev` (the commit taken), so an update
  knows what the pack has changed since.
- It works in a folder with no `.sorcerer/` and no git: the folder is the project.

After it, the pack's generators are the project's: `spellbook list`, then the pack's first generator
(`spellbook new app …`).

### Updating a pack

`spellbook init --update` takes a newer revision of the pack `.sorcerer/pack.toml` records. Each
file is compared three ways: as the pack had it at the recorded commit, as the pack has it now,
and as the project has it. The merge is per file, never inside one:

```
$ spellbook init --update --pack https://github.com/sorcererdev/pack-rust-web@v0.2.0
pack rust-web updated from 1a2b3c4d5e6f to 9f8e7d6c5b4a:
  ! .sorcerer/scry.toml  (changed here and in the pack: yours kept, the pack's in .sorcerer/pack-new/scry.toml)
  - .sorcerer/spellbook/old.toml  (gone from the pack, removed)
  ~ .sorcerer/spellbook/rules.toml  (updated)
  + .sorcerer/spellbook/sequences/aggregate.toml  (new in the pack)
1 file to merge by hand: compare it with its copy under .sorcerer/pack-new/; the next update clears a copy once your file reads the same, or delete it yourself
```

| The pack since the recorded commit | Your copy | What the update does |
|---|---|---|
| changed | untouched | `~` replaced with the pack's |
| new | none | `+` added |
| gone | untouched | `-` removed (a folder left empty goes too) |
| changed or new | changed | `!` yours kept; the pack's written to `.sorcerer/pack-new/<path>` |
| changed | removed | `!` left removed; the pack's written to `.sorcerer/pack-new/<path>` |
| gone | changed | `!` yours kept |
| unchanged | anything | nothing: your change stands, unsaid |
| anything | a copy under `pack-new/` you have not merged | `!` the copy kept and named again (`not merged since an earlier update`) |

- Without `--pack` it takes the recorded repository's default branch. `--pack REPO[@REV]` names
  another revision (a tag, say) or another address for the same repository; the recorded commit
  must be in it. The clone is whole, not shallow, since it reads two revisions.
- The pack's copies go under `.sorcerer/pack-new/`, not beside your files, because generators read
  every file of their `templates/` and `files/`: a stray copy there would be read as a template.
  Merge each by hand. A copy stays until your file reads the same as it (the next update then
  clears it) or you delete it; an update meanwhile names it again, and replaces it with the pack's
  newer copy when the pack changed that file again. When you have edited the copy itself (a merge
  under way) and the pack changed the file again, the update stops, writing nothing, until you
  finish or delete it.
- Line endings do not count: a checkout that turned `\n` into `\r\n` (`core.autocrlf` on
  Windows) leaves your files untouched to the update, and an updated file keeps your endings. A
  file the pack renamed by case alone (`Rules.toml` to `rules.toml`) is moved, not lost, on a disk
  that does not tell case apart.
- A path the update would write or remove that is a link, or goes through one, stops it before
  anything is written (`.sorcerer/spellbook/rules.toml is a link, or goes through one`): the update
  never writes outside the project through a link.
- When the update brings a setting that runs code (a provider's `runner` or `url`, a grammar of
  the project's own), it lists them after the files: an editor that already trusts the project
  would run them, so read them first.
- It never touches `.sorcerer/state/`, the aggregates' records in `.sorcerer/spellbook/records/`, or
  any file the pack never had.
- `.sorcerer/pack.toml` is written last, with the new commit: an update stopped part way (a disk
  that refused a file) leaves the old commit recorded, says what it had already done, and running
  it again finishes it. Removals come before writes, so a folder the pack turned into a file is
  replaced.
- When the pack is at the recorded commit still, it says `pack rust-web is at … already: nothing to
  update` and writes nothing.
- A project with no `.sorcerer/pack.toml`, or one that does not read (it needs `name`, `repo` and
  `rev`), is refused (exit 2) with that said. Files marked `!` do not change the exit code: 0.

## `spellbook holes`

```
$ spellbook holes
field   src/bistro/booking/commands/cancel_table.py:10        ident  its first input
type    src/bistro/booking/commands/cancel_table.py:10        type   that input's type
handle  src/bistro/booking/commands/cancel_table.py:30        block  its first case, from the test file beside it
field   src/bistro/booking/commands/cancel_table__test.py:11  ident  its first input
4 open holes
```

A hole whose `[holes.X]` names a guide has it on the line under it:

```
to_rows  src/features/workouts/adapters/workout_rows.rs:41  block  the rows of one Workout, children in order
         guide: .sorcerer/spellbook/generators/persistence/guidance/mapping.md
```

A hole stays open while its placeholder is in the file: a placeholder that says `hole <name>:`
is found by that text anywhere in the file, a short one (`todo_field`) anywhere too while it
stands in a line that still reads like the line it was written in (on its own line, between the
same signs is enough). A short one alone on its line, with nothing else to recognise it by, is
looked for on its line or within 20 lines of it. Fill it and it is gone. `spellbook holes FILE…` looks only at those files (`./path`, a path from where you stand or an absolute path inside the project all work; one outside it is refused);
`--json` prints the rows.

## The other commands

```
spellbook init --pack REPO[@REV]   copy a pack's .sorcerer/ into the project and record it in .sorcerer/pack.toml
spellbook list                     the generators, a row each (a broken one is a row with its problem)
spellbook show <generator>         its inputs and their choices now (a list: its item pattern), the files it creates, its holes, its examples
spellbook show <generator> --form [--set INPUT=VALUE]…
                                   the form an editor's generator window draws for it (below)
spellbook check [FILE…] [--json]   run the rules over the project (or the named files), and check its regions
spellbook rules FILE [--json]       the rules that look at a file: id, severity, message, why (what conjure tells its writer)
spellbook model [NAME|FILE] [--json]
                                   the aggregates read from the code, or what was read of one (see The domain model)
spellbook tables ROOT [--set tables=CHANGES] [--json]
                                   the tables a root is laid out as, and its record (see A tables input)
spellbook sync [--init NAME] [--check] [--plan] [--json]
                                   refresh the owned regions (see Owned regions below)
spellbook doctor                   the config, the generators, the rules, the regions, the languages and their hole kinds,
                                   each language's tests, whether conjure is installed, trust, holes.json, report.json,
                                   generations.jsonl
spellbook steps [SEQUENCE [--set root=NAME] [--check] [--json]]
                                   the sequences, or where a root stands in one (see Sequences)
spellbook status [ROOT] [--json]   where a root stands in every sequence, its holes, and every root's progress
                                   (see Sequences)
spellbook trust [--revoke]         let the editor's server run here although the project's config runs code,
                                   and run a sequence's checks and the [test] commands as they are now
spellbook test [FILE[:LINE]] [--last | --failed] [--json | --quickfix]
                                   run the tests for a line, a file or the project (see Tests)
spellbook tests-for FILE[:LINE] [--json]
                                   where the tests for a place are, or a test's code (see Tests)
spellbook lsp                      the editor's language server (the editor starts it; see below)
```

`spellbook doctor` says "holes can be conjured in the editor" when `conjure` is on the PATH, and
"holes are filled by hand; install conjure to fill them with a model" when it is not.

Piping any of them into something that stops reading, as in `spellbook show crud | head`, ends the
command quietly with exit 0, with no `Broken pipe` line. (`scry`, `conjure` and `lackey` do the same.)

## Rules and check

A rule is a convention that checks itself. Rules live in `.sorcerer/spellbook/rules.toml`, one
`[rules.<id>]` table each:

```toml
[rules.commands-use-ports]
files    = "src/{app}/{service}/commands/*.py"
exclude  = ["**/__init__.py", "**/*__test.py"]
match    = { any = [
  { kind = "import_statement", regex = "sqlite3" },
  { kind = "import_from_statement", regex = "^from sqlite3" },
] }
message  = "Commands talk to ports, not the database"
```

This rule names no severity, so it is an error.

| key | meaning |
|---|---|
| `files` | a path pattern: `*` is part of one folder or file name, `**` any number of folders (`**.py` is `**/*.py`), `{name}` a name that must be there (it binds one folder, or the part of a name between the text around it). Required |
| `exclude` | a list of path patterns no finding is made in |
| `match` | the short form, below (write this or `query`) |
| `query` | a [tree-sitter query](https://tree-sitter.github.io/tree-sitter/using-parsers/queries/index.html) in the file's language; every `@finding` capture is a finding. A query with no `@finding` is refused when the rule first runs |
| `message` | the sentence a finding says. Required |
| `severity` | `hint`, `warn` or `error` (the default: a rule that names no severity is an error) |
| `since`, `why` | free text for people: when the convention began and why it holds |
| `except_written_for` | `"shared"`: the rule leaves alone every file an aggregate's record lists (`[steps.*] files`) when that record says `shared = true` **and** the model read now reads that root, in that feature, as shared. When they disagree (an owner was added since, the root is gone) or the model cannot be read, the record skips nothing and a `record-stale` warning on it says why. A pack's `user-scoped-sql` uses it: a shared aggregate's SQL has no owner to scope by, so its adapters need no allow comment. A record that cannot be read skips nothing (its files are checked) and is reported as a `record-unreadable` warning on the record, naming the rules that now check every file. Any other value is refused when the rules load |
| `except_annotated` | a regular expression over an annotation's text, exactly as written (spaces included): a finding inside an item that an annotation it matches marks is dropped. The language's `annotations.scm` says what an annotation is and which item it marks (Rust: an attribute and the item after it, other attributes and comments between them allowed, and an inner attribute such as `#![cfg(test)]` and the file, module or block it is written in; Python: a decorator and its function or class). Every annotation of a stacked item counts. A language without `annotations.scm` has no annotations, so the key skips nothing there. A regex that does not compile is refused when the rules load |
| `fix`, `[[rules.ID.fixes]]` | the generators that repair a finding: see [Fixes](#fixes) |

A rule that leaves test-only Rust code alone:

```toml
[rules.no-panic]
files            = "src/**/*.rs"
match            = { kind = "call_expression", regex = "\\.(unwrap|expect)\\(" }
message          = "Return an error instead of panicking"
except_annotated = '^#!?\[cfg\(test\)\]$'
```

An `.expect(…)` inside `#[cfg(test)] mod tests { … }` or a `#[cfg(test)] fn sample()` is not a
finding, also with `#[allow(dead_code)]` or a comment between the attribute and the item, and
neither is one in a file or module that starts `#![cfg(test)]` (the `!?` lets the regex match
that inner attribute too). One under `#[cfg(not(test))]` still is, since that text does not
match. The regex reads the attribute exactly as written: `#[cfg( test )]` (other spacing) does
not match `cfg\(test\)`, and `#[cfg(all(test, feature = "x"))]` needs its own alternative in the
regex. Write the regex in single quotes (a TOML literal string), so its backslashes stay as
written.

`#[cfg(test)] mod tests;`, with the tests in another file (`tests.rs`), marks only that line: the
key does not reach the other file. Leave that file out with the rule's `exclude`
(`exclude = ["**/tests.rs"]`), unless it starts with `#![cfg(test)]` itself.

`missing` (a rule that says what to add) arrives in milestone 2b: a rules file that has it says so
and stops.

The short form is `{ kind, regex, not = { regex }, any = [ … ] }`. `kind` is the syntax node's kind
in the language's grammar (`import_statement`, `call_expression`); `regex` must match the node's
text (the Rust `regex` syntax), `not` must not, and `any` is a list of forms of which any one is a
finding. Spellbook writes it out as a query, so the two forms run on one engine. A line gets at most
one finding for each rule.

`spellbook check` runs every rule over every file whose language the project knows (or just the
files you name) and prints a row for each finding:

```
$ spellbook check
✗ src/bistro/booking/commands/close_table.py:4  commands-use-ports — Commands and queries talk to ports, not the database  (fixes: Use a port the service has)
1 blocking finding
```

A row ends with `(fixes: … · …)` when the rule has fixes.

`!` is a warning, `·` a hint, `✗` an error. A rule is an error unless it says `severity = "warn"`
or `"hint"` (or the project says otherwise, [below](#adopting-check-on-code-with-debt)). The exit code
is 0 when the conventions hold (hints, warnings and baselined findings do not fail), 1 when a new
finding is an error, and 2 when it could not run (the rules, regions, baseline or settings file has
a mistake, which the message names). `--json` prints `{ "checked", "findings": [ … ] }`: each finding
has `rule`, `file`, `line`, `severity`, `message` and a `fingerprint` (seven hex digits that stay the
same when the code is moved or re-indented, or other lines change; see the baseline
[below](#adopting-check-on-code-with-debt)), and, when its rule has fixes, `fixes`: `[{ "index",
"label", "generator", "inputs", "missing" }]`, the inputs the finding settles and the ones still to
give, so an agent can run the fix without reading the rules file (`report.json` does not keep
them). `[spellbook] exclude` in `config.toml` lists files no
rule sees.

To let one place break a rule, say why in a comment on the line or the line above:

```python
# spellbook:allow commands-use-ports — migration, tracked in issue 12
import sqlite3
```

Only a real comment counts: the same words inside a string are ignored.

The reason follows an em dash (` - ` and ` -- ` work too). An allow without a reason still silences
the finding, and leaves a warning, `allow-without-reason`, on the comment; an allow that names no rule
(a typo) silences nothing and is an `unknown-rule` warning.

In the editor, the server checks a file when you open it and when you save it, and shows each finding
as a diagnostic on its line (a hint, warning or error, source `spellbook`, the rule's id as its
code), beside the marks of the holes in the file. Edit `rules.toml` and the next save uses it. A
`rules.toml` that does not load is said once in the editor, and `spellbook doctor` shows the
problem.

The last check is kept in `.sorcerer/state/spellbook/report.json`.

### Adopting check on code with debt

A new rule, or a stricter one, usually finds plenty of old code that breaks it. Fixing it all first
is one giant change; making the rule a warning means nobody notices new breakage. Three things let a
team adopt a rule today and pay the debt down as people touch the code.

**The baseline.** Record what is there now, and fail only on what is new:

```
$ spellbook check --baseline
baselined 1 finding in .sorcerer/spellbook/baseline.toml
$ spellbook check
· src/bistro/booking/commands/create_booking.py:5  commands-use-ports — Commands and queries talk to ports, not the database (python-htmx: ports & adapters)  (fixes: Use a port the service has · Add a port and use it)  (existing)
conventions hold (1 finding, 1 existing, none blocking)
```

`baseline.toml` sits beside `rules.toml`; commit it:

```toml
# Findings recorded by `spellbook check --baseline`: known debt. `spellbook check` shows them as
# existing and fails only on findings not listed here. Re-run --baseline as the debt is paid.

[[baseline]]
file = "src/bistro/booking/commands/create_booking.py"
rule = "commands-use-ports"
fingerprint = "7b9ca4a"
```

- A baselined finding is `·` and ends `(existing)`, whatever its severity, and never fails `check`.
  In `--json` it has `"existing": true`; in the editor it is a hint whose message ends `(existing)`.
- **An entry is what the finding is about, not where**: the rule, the file and the finding's
  fingerprint: the name of the function, method or class around it (none at the top level) and the
  whole line the found code starts on, with the whitespace collapsed. Lines can move above it, other
  lines can change and the definitions can be reordered, and it is still the same finding. The same
  code written in another function is new, and so is a different line in the same function (`write("b")`
  where `write("a")` was recorded, though the rule matches `write` in both). Editing the finding's own
  line, renaming the definition around it or renaming the file makes it new. Each entry stands for one
  finding, so a second copy of the same line pasted beside it is new.
- `--baseline` checks the whole project and writes the whole file from today's findings, of every
  severity. Region findings are never recorded: their fix is `spellbook sync`. Run it to record *less*
  debt, not to bless new findings: once a baseline is there it says what changed,
  `baselined 3 findings in .sorcerer/spellbook/baseline.toml (1 paid off, 0 new)`.
- When code is fixed, its entry is no longer used, and a whole-project `check` says so:
  `1 baseline entry is paid off (spellbook check --baseline records less debt)`.
- `--baseline` takes no files and no `--since` (each mix is refused with exit 2, and the usage
  lines under the refusal show the four forms: files, `--since REV`, `--baseline`, `--texts FILE`),
  and exits 0. A `baseline.toml` that does not parse
  stops every check (exit 2), naming the file.

**A branch is judged on what it touched.**

```
$ spellbook check --since main
✗ src/bistro/booking/commands/__init__.py:1  region-stale — region commands-exports is out of date (+1 −0)  (fixes: Sync region commands-exports)
✗ src/bistro/booking/commands/seat_walk_in.py:3  commands-use-ports — Commands and queries talk to ports, not the database (python-htmx: ports & adapters)  (fixes: Use a port the service has · Add a port and use it)
2 blocking findings
```

`--since REV` (anything git knows as a commit: `main`, `HEAD~3`, a commit id) checks the files that
differ from `REV` on disk, and files git does not track yet, and keeps a rule's finding only when its
line is new or changed since then. A file `REV` did not have is new throughout. Line endings do not
count, so a checkout with `\r\n` is not all new. Every owned region is checked and its findings kept
whatever lines changed, since a new file makes a list stale without touching it. The baseline still
applies, matched over each changed file's whole findings before the lines are kept, and to the code
the branch did not touch first: a pasted copy of baselined code is new under `--since` as under a
full `check`. `--since` leaves `report.json` alone (it is a part of the project), takes no files, and a
commit git does not know stops with git's sentence, exit 2. `--json` adds `"since": "main"`.

**Checking a change before it is written: `--texts`.**

```
$ spellbook check --texts - --json < texts.json
```

`--texts FILE` (`-` for standard input) checks texts that are not on disk yet: a JSON object
`{"files": [{"path": "src/booking/commands/seat_walk_in.rs", "text": "…"}]}`, each text read as
the file at its path (relative to the root). Only the rules run, not the regions (a new file
leaves a list for `sync`, which is not a broken rule); the baseline still marks what is existing;
nothing is written and `report.json` is left alone; a finding offers no fixes (they read the
disk). The exit codes are `check`'s. A path that is absolute or climbs out with `..` stops with
exit 2. Conjure uses it to check a change before it lands
([Conjure](conjure.md#a-change-keeps-your-spellbook-rules)); an agent can too.

**The rules that look at a file: `spellbook rules FILE`.** One row for each rule whose `files` match
the file (and whose `exclude` does not): `commands-use-ports  error  Commands talk to ports`, then
its `why` indented under it; `no rules look at FILE` for none. `--json` prints
`{"rules": [{"id", "severity", "message", "why"}]}` (`why` only when the rule has one); rules the
project turned off in `[spellbook.rules]` are not listed. Exit 0. Conjure uses it to tell its writer
the rules before it writes; you can read it before you write too.

**The project's say: `[spellbook.rules]`.** How strict to be with each rule is the team's choice,
in `.sorcerer/config.toml`, over the rule's own `severity`:

```toml
[spellbook.rules]
commands-use-ports = "warn"   # or hint, error, off
commands-no-panic  = "off"
```

`off` does not run the rule (an allow comment naming it is still a known rule, not `unknown-rule`).
The settings apply everywhere the rules run: `check`, `fix` and the editor. A word other than the four
is refused naming the table and the rule, ``[spellbook.rules] commands-use-ports = "loud" is not a
setting (hint, warn, error or off)``, and a setting for no rule stops the check: ``[spellbook.rules]:
`comands-use-ports` names no rule (the rules are: commands-use-ports, …)``. A rule can
so arrive as a `hint`, become a `warn` once people have seen it, and an `error` once the baseline is
small, each step one line. A region's finding is not a rule: its `severity` is in `regions.toml`.

## Fixes

A rule can name the generators that repair its findings, best first:

```toml
[[rules.commands-use-ports.fixes]]
generator = "use-port"
label     = "Use a port the service has"
with      = { app = "{= app =}", service = "{= service =}", kind = "{= kind =}", unit = "{= stem =}" }
replace   = [
  { enclosing = ["import_statement", "import_from_statement"], text = "" },
  { enclosing = ["expression_statement", "return_statement"], text = "{= ? port_call: block | the same as {= finding =} through self.{= param =} =}" },
]
```

| key | what it is |
|---|---|
| `fix = "ID"` | the short form: one fix, labelled with the generator's `name`, whose `with` passes each slot of `files` on as the input of that name |
| `generator` | a generator of the project |
| `label` | what `check` and the editor show; a template over the same names as `with` |
| `with` | the generator's inputs, each a template over the slots of `files` (`{= app =}`), `{= dir =}` (the file's folder), `{= stem =}` (its name without extension), `{= file =}` (its path) and `{= finding =}` (the found code, on one line). An input not in `with` is asked (an enum with one choice is taken) |
| `replace` | cases tried in order: the first whose `enclosing` node kind is around the finding (the found node itself counts) has that node's whole lines replaced by `text`. An empty `text` deletes them; otherwise it is a template over the generator's inputs and derived names and `finding` (the code replaced), and may hold holes. No case matching stops the plan, naming the node's kind. Without `replace`, the found code stays |

Write `fix` or `fixes`, not both. Each inline table sits on one line (TOML does not let an inline
table span lines). A fix that names no generator of the project, gives an input the generator does
not have, or uses a name in `with` that is neither a slot nor one of `dir`, `stem`, `file`,
`finding` makes the rules file broken: `check` exits 2 naming it and `doctor` shows it.

On bistro, with `import sqlite3` added to a generated command:

```
$ spellbook fix src/bistro/booking/commands/close_table.py:4
spellbook: port: the port it takes (one of the service's ports/) (booking_repository, id_generator, table_repository)
  give it with --set port=VALUE

$ spellbook fix src/bistro/booking/commands/close_table.py:4 --set port=table_repository --plan
Use a port the service has: use-port (2 files changed, 0 new, 0 holes)
  ~ src/bistro/booking/commands/close_table.py        (+3 −2)
  ~ src/bistro/booking/commands/close_table__test.py  (+2 −1)
--- src/bistro/booking/commands/close_table.py
@@ -3,5 +3,5 @@
 from dataclasses import dataclass
-import sqlite3
 
 from bistro.shared.result import Ok
+from bistro.booking.ports.table_repository.table_repository import TableRepository
 
@@ -26,4 +26,5 @@
 class CloseTable:
-    def __init__(self) -> None:
+    def __init__(self, table_repository: TableRepository) -> None:
         """Takes the ports it uses; main.py passes their adapters."""
+        self.table_repository = table_repository
 
--- src/bistro/booking/commands/close_table__test.py
@@ -2,2 +2,3 @@
 from bistro.shared.result import Ok
+from bistro.booking.ports.table_repository.in_memory_table_repository import InMemoryTableRepository
 
@@ -5,3 +6,3 @@
 def command() -> CloseTable:
-    return CloseTable()
+    return CloseTable(table_repository=InMemoryTableRepository())
 
nothing written (--plan)
```

The second fix, `--fix 2` (or `--fix "Add a port and use it"`), asks `port` as a new name and plans
the `port` generator's four new files and the same wiring in one plan, `+` rows above `~` rows.

Without `--plan` the two files are changed and `spellbook check` is clean; run it again and it says
`nothing to do: the fix is already applied` (exit 3). Had the finding been `conn =
sqlite3.connect(path)` (the `attribute` form of the match), that statement would become
`raise NotImplementedError("hole port_call: the same as conn = sqlite3.connect(path) through
self.table_repository")`, a hole like any other.

### A fix in Rust

The same keys work in any language with the captures. Bistro-rs (the Rust corpus,
`corpus/spellbook/bistro-rs/`) has `commands-use-ports` for a command or query that uses `std::fs`,
and a `use-port` fix of the same shape:

```toml
[rules.commands-use-ports]
files    = "src/{service}/{kind}/*.rs"
exclude  = ["**/mod.rs", "src/web/**"]
match    = { any = [
  { kind = "use_declaration", regex = "\\bstd::(fs\\b|\\{[^}]*\\bfs\\b)" },
  { kind = "scoped_identifier", regex = "^(std::)?fs::\\w+$" },
] }
message  = "Commands and queries talk to ports, not the file system (ports & adapters)"

[[rules.commands-use-ports.fixes]]
generator = "use-port"
label     = "Use a port the service has"
with      = { service = "{= service =}", kind = "{= kind =}", unit = "{= stem =}" }
replace   = [
  { enclosing = ["use_declaration"], text = "" },
  { enclosing = ["expression_statement", "let_declaration"], text = "{= ? port_call: stmt | the same as {= finding =} through self.{= param =} =}" },
]
```

Its `use-port` generator inserts `use crate::{= service =}::ports::{= port =}::{= Port =};` at
`end of imports`, a field at `end of class {= Unit =}`, a parameter at `end of parameters in
{= Unit =}::new`, the field in the struct literal at `end of call {= Unit =} in {= Unit =}::new`,
and an `expr` hole for the fake at `end of call {= Unit =}::new in command` (the test helper in the
file's own `mod tests`). On a command whose `handle` writes a file:

```
$ spellbook fix src/booking/commands/seat_walk_in.rs:34 --set port=booking_repository --plan
Use a port the service has: use-port (1 file changed, 0 new, 2 holes)
  ~ src/booking/commands/seat_walk_in.rs  (+6 −4)
holes:
  fake       src/booking/commands/seat_walk_in.rs:48  expr  an in-memory adapter of the port, for the test
  port_call  src/booking/commands/seat_walk_in.rs:36  stmt  the same as std::fs::write(walk-ins.txt, format!(booking:?)).ok(); through self.booking_repository
--- src/booking/commands/seat_walk_in.rs
@@ -7,2 +7,3 @@
 use crate::booking::ports::id_generator::IdGenerator;
+use crate::booking::ports::booking_repository::BookingRepository;
 
@@ -18,2 +19,3 @@
     ids: Rc<dyn IdGenerator>,
+    booking_repository: Rc<dyn BookingRepository>,
 }
@@ -21,4 +23,4 @@
 impl SeatWalkIn {
-    pub fn new(ids: Rc<dyn IdGenerator>) -> SeatWalkIn {
-        SeatWalkIn { ids }
+    pub fn new(ids: Rc<dyn IdGenerator>, booking_repository: Rc<dyn BookingRepository>) -> SeatWalkIn {
+        SeatWalkIn { ids, booking_repository }
     }
@@ -33,3 +35,3 @@
         };
-        std::fs::write("walk-ins.txt", format!("{booking:?}")).ok();
+        todo!("hole port_call: the same as std::fs::write(walk-ins.txt, format!(booking:?)).ok(); through self.booking_repository");
         booking
@@ -45,3 +47,3 @@
     fn command() -> SeatWalkIn {
-        SeatWalkIn::new(Rc::new(SequentialIds::default()))
+        SeatWalkIn::new(Rc::new(SequentialIds::default()), todo!("hole fake: an in-memory adapter of the port, for the test"))
     }
nothing written (--plan)
```

Applied, it builds (`cargo test` compiles, warnings aside) and the test is red on `hole fake` until
you pass the in-memory adapter. The found code goes into an instruction without quotes,
backslashes or braces, since `todo!("…")` is a format string. The second fix, *Add a port and use
it* (`add-port`), runs the `port` generator and then `use-port` in one plan: the port's two files,
`pub mod clock;` in `ports/mod.rs` (the `ports` region) and the rewiring; it builds. The struct's
fields are expected to end with a comma, as rustfmt writes them.

`spellbook fix FILE:LINE` takes the finding on that line (`--rule ID` picks when two rules fire on
it), `--fix N|LABEL` (the first fix when not given), `--set` for the inputs the finding does not
settle, `--plan` and `--json` (the plan). The exit code is 0 when it was applied, 1 when the plan
stopped (the finding is gone, no `replace` case fits, a phrase does not resolve) or a file was
refused, 2 when an input is to give, and 3 when there is nothing to do.

What keeps a fix safe:

- **Planned before written.** The finding is found again in the file as it is now; every new and
  changed file a language covers is parsed; a phrase that does not resolve stops the plan.
- **The plan is the whole change.** `--plan` shows new files whole and changed files as hunks.
- **Changed files land first, and only onto the text the plan saw.** A file edited since the plan
  is refused and nothing is written. New files are never written over a file that appeared.
- **Twice is a no-op.** Each insert has its `unless`, so the second run has nothing to do.
- **Nothing runs by itself.** A fix is an offer: never on save, never from `check`. A finding still
  has its other exit, `# spellbook:allow RULE — reason`.

A fix never calls a model, never edits a file it did not show, and never touches `main.py` unless a
generator's edit says so.

A generator applied from the editor (`:Spellbook new`, a plan's Apply) writes every file it
changes that you do not have open straight to disk, so the project builds at once: a `crud` that
adds a line to six `mod.rs` files you never opened leaves them saved, not as hidden unsaved
buffers. A changed file you have open gets the change in its buffer, one edit you can undo; the
apply's reply names the files written to disk (`saved_to_disk`), and the plugin saves an open
buffer that had no unsaved edits of yours before the apply.

In an editor, the language server (`spellbook lsp`) offers each fix as a quick fix on the finding's
line, `spellbook: Use a port the service has` first (preferred) and `spellbook: Add a port and use
it` after. Applied from the editor, the changed files land as one edit you can undo in each file
(they are left unsaved, for you to look at and save), then the new files are written. Until you
save a changed file its marks follow the fixed text, not the old one on disk, also when the editor
opens the file to land the edit. If you typed
in the file since the plan, nothing is applied and you are told `close_table.py changed since the
plan; nothing was applied: fix again`. An editor that cannot apply edits gets the changed files
written to disk, and is told so once. See [Fixes in VS Code](#fixes-in-vs-code) and [Fixes in Neovim](#fixes-in-neovim).

## Owned regions and `spellbook sync`

Some code is a list of everything of a kind: the `pub mod` lines of a `mod.rs`, the re-exports of an
`__init__.py`. Such a list should never be typed. An **owned region** is a block spellbook rewrites
whole from the files on disk, between two comment lines that say so, every time anything runs: `new`,
a fix, `sync`. The list is sorted, so two branches that each add a module merge cleanly; delete a file
and its line goes; a hand edit inside the block is overwritten, and the block says it will be.

### Declaring a region

Regions live in `.sorcerer/spellbook/regions.toml`, beside `rules.toml`, one `[regions.NAME]` each
(bistro-rs's, from the corpus):

```toml
# The lists spellbook keeps. Hand edits inside a region are overwritten: edit this file, or
# add and remove the files it lists.

# commands/, queries/, models/ (and web/bookings/): one `pub mod` line per sibling file.
[regions.modules]
file    = "src/{service}/{kind}/mod.rs"
exclude = ["src/*/ports/mod.rs"]
query   = { glob = "{= dir =}/*.rs", exclude = ["{= dir =}/mod.rs"] }
item    = "pub mod {= stem =};"
init_at = ["after last line matching ^pub mod ", "end of imports"]

# ports/: one line per port, and a port is a folder with its mod.rs.
[regions.ports]
file    = "src/{service}/ports/mod.rs"
query   = { glob = "{= dir =}/*/mod.rs" }
item    = "pub mod {= parent =};"
init_at = ["after last line matching ^pub mod ", "end of imports"]
```

| key | what it is |
|---|---|
| `file` | the file(s) that hold the block: a path pattern as a rule's `files` (`*` one name, `**` any folders, `{slot}` a name bound for `query` and `item`). A pattern that matches several files is a **family**: one region in each. Required |
| `exclude` | path patterns `file` may match but the region leaves alone (`src/*/ports/mod.rs`, which `ports` keeps) |
| `query` | `{ glob = "…", exclude = ["…"] }`: what to list. Each file the glob matches is one item. `*` stays inside one folder and `**` crosses folders. Required |
| `item` | the line written for each match, a template. Lines are trimmed, empty ones dropped, each kept once, sorted. Required |
| `init_at` | where `sync --init` puts the markers: a phrase, or a list tried in order, as an insert's `at` (`end of imports`, `after last line matching ^pub mod `, `start of file`). Default `end of imports`. A phrase that lands inside another region's block (its last `pub mod` is that block's last item) puts the markers just after that block, so two regions in one file sit one after the other, never one inside the other |
| `comment` | the marker lines' comment syntax, for a file no language covers (a `Cargo.toml`); a file a language covers takes the language's `comment` and may not set it |
| `severity` | of the `region-stale` finding: `error` (the default), `warn` or `hint` |

The names a template may use differ between the two keys, because one is about the region's file and
the other about each file it lists:

| name | in `query` | in `item` |
|---|---|---|
| the slots of `file` (`{= service =}`) | yes | yes |
| `{= dir =}` | the region file's folder | the listed file's folder |
| `{= file =}` | the region file's path | — |
| `{= path =}`, `{= stem =}`, `{= parent =}` | — | the listed file's path, its name without the extension, its folder's name |

Filters work as in templates (`{= stem|pascal =}`). A mistake in `regions.toml` names the region and the
key (`region modules: `quary` is not a key; did you mean `query`?`); `sync` and `check` stop on it
with exit 2, and every `new` says `regions are not being refreshed: …` and goes on without them.

### The markers

```rust
//! Commands: each changes the bookings, and holds the booking rules for its change.

// spellbook:region modules (from src/booking/commands/*.rs; edit .sorcerer/spellbook/regions.toml, not this block)
pub mod create_booking;
// spellbook:end modules
```

Both lines begin with the file's comment marker (from its language's `language.toml`; nothing in
`regions.toml` names it), then `spellbook:region NAME` or `spellbook:end NAME`. The opening line may
carry anything after the name (a template may write a bare `// spellbook:region modules`); sync rewrites
it, so the glob you read is the current one. Every line of the block takes the opening marker's
indentation, and the file keeps its line endings. One pair per region per file: an opening without its
end, two openings, or an end before its start is broken, and stops every plan, naming the file and the
line, with nothing written. Fix the markers by hand.

### On the command line, bistro-rs

Nothing is set up yet:

```
$ spellbook sync --check
region modules is not set up in src/booking/commands/mod.rs, src/booking/models/mod.rs, src/booking/queries/mod.rs, src/web/bookings/mod.rs  (run spellbook sync --init modules)
region ports is not set up in src/booking/ports/mod.rs  (run spellbook sync --init ports)
nothing written (--check)
$ spellbook sync --init modules
sync (4 files changed)
  ~ src/booking/commands/mod.rs  (region modules: set up, 1 item)
  ~ src/booking/models/mod.rs    (region modules: set up, 3 items)
  ~ src/booking/queries/mod.rs   (region modules: set up, 1 item)
  ~ src/web/bookings/mod.rs      (region modules: set up, 3 items)
region ports is not set up in src/booking/ports/mod.rs  (run spellbook sync --init ports)
$ spellbook sync --init ports
sync (1 file changed)
  ~ src/booking/ports/mod.rs  (region ports: set up, 2 items)
$ cargo test      # still green: nothing is declared twice
```

The markers went in after the last `pub mod` line, and the hand-written `pub mod create_booking;`
**moved into the block**: a line outside the new block that is exactly an item is adopted, so the file
compiles right after `--init`. From now on the block is the list:

```
$ spellbook new command --set service=booking --set command=cancel_table
command (1 new, 1 changed, 4 holes)
  + src/booking/commands/cancel_table.rs  (34 lines)
  ~ src/booking/commands/mod.rs           (region modules: +1 −0)
holes:
  …
$ cargo test      # compiles; red on the holes, as the convention intends

$ rm src/booking/queries/get_day_schedule.rs
$ spellbook check
✗ src/booking/queries/mod.rs:3  region-stale — region modules is out of date (+0 −1)  (fixes: Sync region modules)
1 blocking finding
$ spellbook sync
sync (1 file changed)
  ~ src/booking/queries/mod.rs  (region modules: +0 −1)
$ spellbook sync
regions up to date (5 regions)
```

### On the command line, bistro (Python)

Python has no `pub mod`, but the same list in another coat: a package's `__init__.py` re-exporting what
is in the package, so `from bistro.booking.commands import CancelBooking` works:

```toml
[regions.commands-exports]
file    = "src/{app}/{service}/commands/__init__.py"
query   = { glob = "{= dir =}/*.py", exclude = ["{= dir =}/__init__.py", "{= dir =}/*__test.py"] }
item    = "from .{= stem =} import {= stem|pascal =}"
init_at = "end of imports"
```

```
$ spellbook sync --init commands-exports
sync (1 file changed)
  ~ src/bistro/booking/commands/__init__.py  (region commands-exports: set up, 2 items)
```

```python
# spellbook:region commands-exports (from src/bistro/booking/commands/*.py; edit .sorcerer/spellbook/regions.toml, not this block)
from .cancel_booking import CancelBooking
from .create_booking import CreateBooking
# spellbook:end commands-exports
```

`end of imports` in an empty file is its start. `spellbook new command --set command=cancel_table` then
shows `__init__.py` no longer as `= … (exists, skipped)` but as `~ …/__init__.py (region
commands-exports: +1 −0)`: one row per file, and a file a region changes is `~` whatever its `create`
edit said. The marker is `#` because Python's `language.toml` says so.

### The commands and their exit codes

```
spellbook sync                  write the owned files again and refresh every region now (after a
                                hand-made file, a rename, a revert)
spellbook sync --init NAME      set up the region NAME in every file it matches that has no markers yet;
                                files with markers are left alone (and refreshed)
spellbook sync --own GEN --set INPUT=VALUE …
                                take GEN's owned files over (see Owned files)
spellbook sync --check          write nothing; exit 1 when an owned file or a region is out of date,
                                or a region is not set up (a linter for hooks and CI)
spellbook sync --plan           write nothing; print the refresh as a plan, with each file's hunks
spellbook sync --json           with any of the above: the plan (or what was applied) as JSON
```

The exit code is 0 when the regions are up to date (also when there was nothing to do: that is the
happy state) or were brought up to date; 1 when the plan stopped (broken markers, a write refused
because the file changed since the plan) or `--check` found work; 2 when it could not run (a
`regions.toml` that does not load, no region by that name, spellbook off).

In JSON a region's file is a changed file with `"region": "modules"` (and `"set_up": 3` for one
`--init` set up); a plan's `"notes"` are its one-line hints. `check --json` gives a region's findings
`"rule": "region-stale"` (or `"region-not-set-up"`, `"region-broken"`), `"region"`, `"added"`,
`"removed"`, and `"fixes": [{ "index": 1, "label": "Sync region modules", "generator": "sync",
"inputs": { "region": "modules", "file": "src/…/mod.rs" }, "missing": [] }]`, so an agent runs
`spellbook sync` without reading anything else; `spellbook fix FILE:LINE` on a region's finding runs that
sync (`--init NAME` for a region not set up). A sync applied is a line of `generations.jsonl` whose
generator is `"sync"`, and its `changed` entries carry `region`. `spellbook doctor` has a `regions` row:
`2 declared, 5 files, 1 not set up (ports in src/booking/ports/mod.rs)`.

### The rules

- **Only between the markers.** A region changes the lines from its opening marker to its closing marker
  and nothing else; `--init` adds the two lines at `init_at` and removes only lines outside every block
  that equal an item (they are adopted into the new block).
- **Never a lost line.** A plan that would remove any other line (a hand-written line, another region's
  markers) stops before writing, naming the file, the line and its text (`src/booking/parts/mod.rs:6:
  syncing region part-files would lose this line (…), which no block adopts; nothing was written`). A file whose blocks are nested (one
  region's markers inside another's) stops this way: move the inner block out by hand.
- **Whole block, from the files.** Sorted (by bytes, so every platform sorts alike), each line once,
  rendered from the files on disk: a second `sync` says `regions up to date`, and `check` after `sync`
  is clean.
- **Every plan refreshes.** `new` and every fix refresh every region at the end of the same plan, over
  the project as the plan leaves it: a file the plan creates is listed at once. A region not set up is a
  note at the end of the plan, never a silent skip.
- **A hand edit inside the block is overwritten.** The opening marker says so and names the file to edit
  instead. A line you want kept goes outside the block, or becomes a file the query lists.
- **Checked like the rules.** A stale block is the finding `region-stale` (an error, or the region's
  `severity`) on its opening marker's line, with the fix *Sync region NAME*; a file the region matches
  without markers is `region-not-set-up` (a warning on line 1, fix *Set up region NAME*); broken markers
  are `region-broken` (an error, no fix: mend them by hand).
- **What sync never does.** It never removes or creates a file (a deleted file only loses its line),
  never touches a fenced path, never calls a model, and never writes a file that changed since the plan.

### In the editor

1. **On save.** Write `src/booking/commands/close_table.rs` by hand and save it: the server
   refreshes every region and `commands/mod.rs` gains `pub mod close_table;`. When `mod.rs` is open
   in the editor the change lands in its buffer as one edit labelled `spellbook: sync region
   modules` (one `u` / `ctrl+z` takes it back; the buffer is left unsaved for you to see), made
   over what the buffer holds, your unsaved lines included, and tied to the buffer's version, so
   an editor whose buffer moved on refuses it; when it is not open it is written to disk, so
   `cargo test` sees it at once. Each file synced is said:
   `spellbook: synced region modules in src/booking/commands/mod.rs (+1 −0)` (Neovim's message
   line, VS Code's status bar). A buffer the sync landed in and you have not saved is read as the
   sync left it, so a second save does not send the same lines again. Nothing else is touched, and
   an untrusted project syncs nothing. An editor that refuses the edit is told
   `spellbook: region modules in src/booking/commands/mod.rs was not synced (the editor refused the
   edit); run spellbook sync`, and the block keeps its finding.
2. **Sync on save off.** `[spellbook] sync_on_save = false` in `.sorcerer/config.toml` (the
   project's choice, not the editor's) leaves the block as it is: an open region file shows
   `region-stale` on its opening marker, an error squiggle like a rule's, `region modules is out
   of date (+1 −0)`, and the editor is told once `spellbook: 1 region out of date; run spellbook
   sync`. The same finding shows when the drift came from outside the editor (a `git checkout`, a
   file deleted in a terminal) as soon as you open or save the region file. Broken markers or a
   `regions.toml` that does not load stop the sync on save, said once with the command line's
   sentence.
3. **The quick fix.** `region-stale`'s lightbulb (or `ctrl+m f`, `<leader>mf`) offers
   `spellbook: Sync region modules`, preferred; `region-not-set-up` (line 1 of a matching file
   without markers) offers `spellbook: Set up region modules`, which is `sync --init modules`.
   Either shows the plan as a fix's is shown, `~ src/booking/commands/mod.rs (region modules: +1
   −0)` with its diff (VS Code's diff view; Neovim's float with `DiffAdd`/`DiffDelete`), and Apply
   lands it through the editor.
4. **spellbook: Sync regions** (`ctrl+m b s`; Neovim `:Spellbook sync`, `<leader>mbs`) runs the whole refresh
   the same way: the plan with every stale region, then Apply; nothing to do says `spellbook:
   regions up to date`, and a project that declares no regions says `no regions here: declare
   them in .sorcerer/spellbook/regions.toml`, as the command line does. Apply (here and from the quick fix) follows the same split as a save: a
   region file open in the editor changes in its buffer, tied to its version; one not open is
   written to disk. In Neovim a region file with unsaved changes of your own is refused by
   name first. It is New entered at the plan with the generator `sync`: nothing is asked, and no
   hole session follows.

A `new` or a fix planned in the editor shows its region rows the same way, `~ path (region NAME:
+a −r)`, beside its own files.

## Owned files

An owned region keeps a list inside a file. An **owned file** is the whole-file sibling: a file a
generator writes whole, and that `spellbook sync` (and a save in the editor) writes again whenever
its template would now give something else. It is for code that is pure mapping, made from the
model and the tables and never the person's to write: a pack's rows file is the example.

### Marking it, and what it writes

A `create` edit takes `owned = true`:

```toml
[[edits]]
create   = "src/features/{= root_feature =}/adapters/{= root|snake =}_rows.rs"
template = "rows.rs.dt"
owned    = true
```

The generator does not load when an owned edit could not be written again whole: its template
holds a hole someone fills (only `[holes.X] source = "derived"` holes, which the inputs fill, are
allowed: a filled hole would be lost at the next writing), or the edit also has `on_exists`,
`copy` or `each` (`[[edits]] 1: owned = true goes without each: …`).

The plan that creates the file writes its first line, in the comment marks of the file's language,
so no pack can forget it:

```rust
// spellbook:owned by persistence. Edits are lost: spellbook sync writes this file again (template .sorcerer/spellbook/generators/persistence/templates/rows.rs.dt, inputs in .sorcerer/spellbook/owned.toml).
//! The rows of one workout: …
```

A file whose language has no comment cannot be owned, and the plan stops saying so (`… cannot be
owned: its language has no comments, so the file cannot carry the line saying spellbook owns it;
nothing was written`). The same plan lists the file in `.sorcerer/spellbook/owned.toml`, a committed
file (see [The files it writes](#the-files-it-writes)), with the generator and the inputs it was
given. Running the generator again on a file spellbook owns writes it again and updates its entry;
a file that is there and that spellbook does not own stops the plan, naming the way out:

```
spellbook: src/features/workouts/adapters/workout_rows.rs is there, and spellbook does not own it; nothing was written (to have spellbook own it, run spellbook sync --own persistence with the same --set …; --plan shows the difference first)
```

### How sync keeps it

`spellbook sync` keeps the owned files first, then the regions, in one plan. For each file
`owned.toml` lists, it loads the generator, binds the inputs against the project as it is now,
renders the owned edit whose path is that file, puts the owned line on top, and compares the
result with the file. When they differ (or the file was deleted) the plan writes the whole file:

```
$ spellbook sync
sync (1 file changed)
  ~ src/features/workouts/adapters/workout_rows.rs  (owned by persistence: +12 −3)
$ spellbook sync
owned files up to date (1 file)
```

- **A formatter is not a difference.** The two texts are compared by their tokens and their
  parse tree, as the language's parser reads them: spaces, line breaks, line endings (`\r\n` or
  `\n`) and a comma before a closing bracket do not count; every other token, comment and string
  does, and so does what the layout means (a line moved out of its block in a language where
  indentation nests code; `(1,)` against `(1)`). `cargo fmt` reflowing the file leaves it up to
  date, so sync and the formatter never trade edits. (A file of a language with no grammar is
  compared as text, line endings aside.) A file written again keeps the line endings it had. A
  template should still come out formatted.
- **The tables are the approved ones.** A tables input is bound to the tables the root's record
  approved, not the layout the model would give now: the rows file changes together with the
  repository and the migration, when the step that approves tables runs again. While the model has
  changed since the tables were approved (the record is stale), the file is left as it is:
  `src/…/workout_rows.rs waits: the model changed since its tables were approved (Workout.place is
  new); run persistence again`. A root with no record keeps the tables the file was made with.
- **What sync leaves.** When the inputs no longer bind (the root does not read while you are half
  way through an edit, a table change names a field that is gone, the generator lost the edit), the
  file is left as it is, said as `src/…/workout_rows.rs is not kept current: …`; nothing is deleted.
  A file whose first line no longer says `spellbook:owned` is left too: you took it back.
- **What sync never does.** It never touches a file `owned.toml` does not list (a file from before
  this change is never converted), never one whose owned line is gone, and never writes one that
  changed since the plan.
- **A hand edit is written again.** The file differs from what the template gives, so the next sync
  replaces it; the owned line is the warning. On the command line git has your text. Change the
  model or the template instead.

A sync that leaves some says so in its count, `owned files up to date (1 of 2; 1 left)`, then
each one's sentence. An `owned.toml` that does not read stops `sync` and `check` with exit 2.
An owned edit may not use the built-in `timestamp` (a sync issues none): the generator does not
load.

`spellbook sync --check` lists `src/…/workout_rows.rs is out of date (+1 −1)  (run spellbook sync:
spellbook owns it)` (or `… is missing`) and the files it leaves, and exits 1; `--plan` shows each
file's diff. In JSON an owned file is a planned file with `"owned": { "generator": "persistence",
"made_from": "Workout" }`.

### Taking a file over, and back

`spellbook sync --own GENERATOR --set INPUT=VALUE …` plans only that generator's owned edits, with
the inputs given (a tables input bound to the approved tables, as sync binds it), replaces the
files that are there, and writes their entries in `owned.toml`. With `--plan` it shows the
difference and writes nothing. It is how a hand-written file becomes owned, on purpose:

```
$ spellbook sync --own persistence --set root=Exercise --plan
sync (2 files changed)
  ~ src/features/exercises/adapters/exercise_rows.rs  (owned by persistence: +40 −31)
  + .sorcerer/spellbook/owned.toml                     (7 lines)
…
nothing written (--plan)
```

To take a file back, remove its entry from `owned.toml` and the file's first line.

### Owned files in `check` and in the editor

- `check` gives `owned-stale` (an error, on line 1, with the fix *Write it again*, which is `sync`;
  `spellbook fix FILE:1` runs it),
  `owned-waits` (a warning: a field added to a stored root does not fail the check until the
  tables are approved again) and `owned-broken` (a warning: the inputs do not bind, or the owned
  line is gone).
- **On save.** A save that makes an owned file differ (the template changed, or the model it reads
  changed while no record holds its tables; a file whose tables a record approved waits instead,
  above) writes it again, as a save syncs a region: an open file changes in its buffer as one edit
  tied to its version (labelled `spellbook: write workout_rows.rs again`; one `u` takes it back),
  a file not open is written to disk, each said as `spellbook: wrote workout_rows.rs again (+12
  −3)`. Saving the owned file itself after an edit puts the template's text back in the buffer,
  and says why: `spellbook: workout_rows.rs is spellbook's: written again. Change Workout (then run
  persistence again) or the template instead.` (a file whose tables a record approved follows the
  model only once the step that approves tables runs again; without tables it says `Change
  Workout or …`). An owned file open with unsaved changes is never written
  over when another file is saved: it is left, and said once, `spellbook: workout_rows.rs has
  unsaved changes; spellbook did not write it again (save or undo them, then save)`. A file sync
  leaves (the root half typed, a stale record) is said once, not at every save. `sync_on_save =
  false` leaves them to their findings (`spellbook: 1 owned file out of date; run spellbook
  sync`).
- Conjure and the lackey are told that a file whose first line says `spellbook:owned` is written
  whole by spellbook, so they do not edit it.
- `spellbook doctor` has an `owned files` row: `1 file (src/…/workout_rows.rs); spellbook sync
  --check says which are out of date`.

## Tests

Spellbook runs your project's tests the way your project runs them, and draws the results the
same way in the terminal, in Neovim and in VS Code. It never guesses: where tests live, what a
test looks like and how the runner is called are three facts a pack or your project writes down,
in the language's own file.

### Where tests live, what a test is, how they run

All of it is the `[test]` table of `.sorcerer/languages/<name>/language.toml` (a pack ships it;
no language sorcerer ships has one), and one query file beside it. For a Rust project whose tests
live in `x_test.rs` beside `x.rs`, compiled in as `x::tests` (`#[cfg(test)] #[path = "x_test.rs"]
mod tests;`), and run with `cargo test`:

```toml
# .sorcerer/languages/rust/language.toml
[test]
# Where a file's tests live: {= dir =} is its folder, {= stem =} its name without the extension.
tests_for = "{= dir =}/{= stem =}_test.rs"

# What the runner calls one test, and what selects every test of one file.
test_id = "{= code_module =}::tests::{= name =}"
file_id = "{= code_module =}::tests::"

# One command a scope. {= ids =} becomes one argument per chosen test.
run_tests = ["cargo", "test", "--lib", "--", "--exact", "{= ids =}"]
run_file  = ["cargo", "test", "--lib", "--", "{= file_id =}"]
run_all   = ["cargo", "test", "--lib"]

# How to read what it prints.
format = "lines"

[test.lines]
passed   = '^test (.+) \.\.\. ok$'
failed   = '^test (.+) \.\.\. FAILED$'
skipped  = '^test (.+) \.\.\. ignored'
# A failure's own lines: from `opens` (group 1 the test) to the next `opens` or `closes`.
opens    = '^---- (.+) stdout ----$'
closes   = '^failures:$'
location = 'panicked at ([^ :]+):([0-9]+):[0-9]+:$'
# The run could not start: nothing was tested.
broken   = '^error(\[E[0-9]+\])?: '
```

```scheme
; .sorcerer/languages/rust/queries/tests.scm: a function under #[test] or #[tokio::test]
((attribute_item (attribute [(identifier) @_a (scoped_identifier name: (identifier) @_a)])) @test
  . [(attribute_item) (line_comment)]*
  . (function_item name: (identifier) @test.name) @test
  (#eq? @_a "test"))
```

| key | what it is |
|---|---|
| `tests_for`, `dir_replace` | where a file's tests are (see [Where your tests live](conjure.md#where-your-tests-live)); read backwards too, so a test file knows its code file. `"{= dir =}/{= stem =}.rs"` (tests in the same file) is allowed |
| `test_id` | what the runner calls one test. Slots: `{= file =}` (the test file from the root), `{= dir =}`, `{= stem =}`, `{= name =}` (the test's name), `{= groups =}` (the names of the groups around it, joined by the language's unit separator), `{= module =}` and `{= code_module =}` (the names the code imports the test file and its code file by, from `[imports] resolve` read backwards: `src/features/workouts/domain/workout.rs` is `features::workouts::domain::workout`) |
| `file_id` | what selects every test of one file, over the same slots but `name` and `groups` |
| `run_tests`, `run_file`, `run_all` | the command for some tests, a file's tests, every test. No shell: one string an argument. An argument that is exactly `{= ids =}` becomes one argument per test; `{= file_id =}` is the file's id |
| `format` | `"lines"` (read with `[test.lines]` as the lines arrive) or `"junit-xml"` with `report = "<path>"` (the JUnit report the runner writes, read when it ends; each `<testcase name>` is a test, so `test_id` must give that `name`) |
| `root` | marker files, such as `["Cargo.toml"]`: the runner runs in the nearest folder above the test file holding one (a workspace's crate), and the module slots name a file from there (`crates/app/src/a/b.rs` is `a::b`). Without it, in the project's root |
| `timeout` | seconds after which a run is stopped. No default: a run goes on until it ends or you stop it |
| `[test.lines]` | `passed` and `failed` (required), `skipped`, `opens`, `closes`, `location` (group 1 the path, group 2 the line), `broken`, `not_message` (lines of a failure's first paragraph that are the runner's advice, such as `^note: `, left out of its message): regular expressions over each line, colour codes taken out first. A test known only by a failure's own lines failed |

No key fills itself in from another: a run whose command is missing stops with a sentence naming
the key (`[test] run_file is missing for rust: add it to .sorcerer/languages/rust/language.toml`),
and every key is read strictly, so a typo is an error, not a silent default. `tests.scm` captures
`@test` (the whole test; written on the attribute and the function, the test runs from the
first to the last, so the attribute's line is inside it) and `@test.name`, and may capture `@test.group` with `@test.group.name`
(a `describe`, a test class, a module of tests). A language with `[test]` and no `tests.scm` still
runs a file's tests and jumps between files; "the tests here" then says `no queries/tests.scm for
rust: running the file's tests`.

Other runners are the same table with other words. nextest is `run_tests = ["cargo", "nextest",
"run", "--no-fail-fast", …]` with its own `[test.lines]` (`'^\s+PASS \[.*\] +\S+ (.+)$'`, `FAIL`);
pytest needs no module slots: `test_id = "{= file =}::{= name =}"`, `file_id = "{= file =}"`.

### Which tests are for this line

Given a line, the tests chosen are, in this order (the results' header says which rule chose them):

1. The line is inside a test: that one test (`add_set_appends`).
2. The line is in a test file, outside every test: the file's tests.
3. The line is in a unit of a code file: the tests in its test file that call the unit's own name
   (the last part of `Workout::add_set`): `1 test for Workout::add_set`.
4. No test calls it: all the tests of the test file, said plainly: `no test here calls clear:
   running all 14`.
5. The line is outside every unit: the test file's tests.
6. The test file is not there: nothing runs, `no tests yet for workout.rs: they would be in
   src/features/workouts/domain/workout_test.rs`.

Tests are not matched by their names (`test_add_set_…`): the calls say it.

### `spellbook test` and `spellbook tests-for`

```
spellbook test FILE:LINE            the tests for that line
spellbook test FILE                 the file's tests (a code file's: its test file's)
spellbook test                      every test (run_all of the one language that sets it)
spellbook test --last               what the last run asked, asked again of the [test] table as it is now
spellbook test --failed             the tests that failed in the last run, by their ids through run_tests
spellbook test … --json             the whole run as JSON when it ends
spellbook test … --quickfix         one line a failure: path:line:1: test: message
spellbook tests-for FILE[:LINE]     where the tests for that place are (from a test: the code it calls first)
```

The runner's lines print as they come, then the results:

```
workout_test.rs · 2 tests for Workout::add_set    1 failed · 1 passed · 4.2 s

  ✗ add_set_refuses_a_negative_weight             workout_test.rs:41
      assertion `left == right` failed
        left: Ok(())
       right: Err(NegativeWeight)
      ▸ output (12 lines)
        …
  ✔ add_set_appends
```

Coloured by what each part is when the output is a terminal (`NO_COLOR` turns it off). Exit 0
when the tests passed (or none ran), 1 when one failed (or the run was stopped), 2 when the run was
broken (it did not compile: `broken: error[E0425]: …` with the whole output) or nothing could run.
Nothing is cut: every line of output is kept. Tests run on the files as saved, in the project, so
the runner's own build cache is used. ctrl-c (or the terminal closing, or a termination signal) stops the run and everything it
started. A test file or a report outside the project (an absolute path, or one with `..`) is
refused, and so is a test id or a file id that starts with `-`.
`:cexpr system('spellbook test --quickfix')` fills vim's quickfix list.

The last run is kept whole in `.sorcerer/state/tests/last.json`, with what was asked (the place,
the file, or the ids). `--last` and `--failed` ask that again of the `[test]` table as it is now:
a command is never run from that file, and a test id that starts with `-` is refused (it would
reach the runner as an option). A run that names known tests and gets no result says `no test
matched the ids it ran with`: `test_id` does not say what the runner calls them. A run you stop
is not kept. With `format = "junit-xml"` the report is removed before each run, so an old one is
never read. `spellbook doctor`'s `tests` row
names each language's runner and whether it is on the PATH, how many tests `tests.scm` describes,
and where the table comes from: `rust: runner cargo (found) · tests.scm 1 pattern · [test] from the
project`.

### Tests in the editor

The editor's server runs the same commands, only in a project on your trust list with these very
settings: `spellbook trust` lists every key of each language's `[test]` table (and of its
`[imports]` when your project sets one, since the test ids are made from it) beside the sequences'
checks, since each changes what runs, where, or what is read and removed (an argument holding
anything but printable ASCII, letters and digits, or a space between words, is shown quoted). Any
changed key needs `spellbook trust` again (so does any project with sequence checks once, after
updating to 0.16.1: what is trusted is now recorded so that no argument can pass for the next
command, and `spellbook doctor`'s `trust` row says the commands changed until you run it); until then nothing runs and the test actions are not
offered. Trust covers those two tables only: a language's `files` and `unit_separator` only pick
which trusted table runs and how a name is joined. A test file or a report reached through a
link that leads out of the project is refused when it is used. On every line of a file that has a test file (or is one),
the server offers `spellbook: Test here`, `spellbook: Test this file` and `spellbook: Go to tests`
(in a test file, `spellbook: Go to the code`), so any editor's code-action menu runs them. A run
shows a progress line, and each failure is an error on its test (source `spellbook test`, with
where it failed as related information when that is elsewhere); it goes when a run covers the test
again (a run of every test that ends covers every failure shown), or when you change the test and
save. A run that is stopped, times out or does not compile leaves the failures as they were. One run at a time: a new run stops the one going.
Neovim and VS Code draw the results in a buffer of their own (below); any other editor gets a
message when the run ends.

## In Neovim

Install `spellbook` (`sorcerer-spellbook-installer`, the same line as scry's with `spellbook` for
`scry`, or `cargo install sorcerer-spellbook`) and [sorcerer.nvim](https://github.com/sorcererdev/sorcerer.nvim),
and turn it on, which the plugin keeps off until you ask:

```lua
require("sorcerer").setup({ spellbook = { enabled = true } })
```

The plugin binds `<leader>mg` (generate…) to `:Spellbook new` and `<leader>mf` (fix this) to
the line's spellbook fix (else the line's preferred quick fix of any server), and spellbook's own
group, `<leader>mb`: `<leader>mbg` generate…, `<leader>mbf` fix (`:Spellbook fix`, the spellbook
fix only), `<leader>mbk` check this file (`:Spellbook check <file>`), `<leader>mbs` sync regions
(`:Spellbook sync`) and `<leader>mbh` list holes (`:Spellbook holes`, the open holes of the
project in the quickfix list). `<leader>mu` undoes the last change whichever tool made it, so
after a plan is applied it is Neovim's undo in each file the plan changed. The whole table,
with conjure's keys, is in [Editors](editor.md#keys). `keys = false` binds none; a key you
already mapped is skipped and listed by `:checkhealth sorcerer`. `:Spellbook check [file…]` runs
`spellbook check --json` (on the named files, or the whole project) in the project root and
fills the quickfix list with the findings (opened when there are any, else `spellbook:
conventions hold`); findings on the file you save already show as marks.

The marks have their own looks, apart from scry's: a hole is `◇` (`SorcererHole`, linking
`Special`) with its placeholder underlined (`SorcererHolePlaceholder`, `DiagnosticUnderlineHint`); a
rule finding is `≡` in its severity's colour (`SorcererRuleError`, `SorcererRuleWarn`,
`SorcererRuleHint`, linking `DiagnosticSign*`); a conjured change is `✦` (`SorcererConjured`).
`spellbook.signs = { hole = "◇", rule = "≡" }` sets the glyphs and `false` gives Neovim's own
display back (`conjure.sign` for the star).

| setting | default | what it does |
|---|---|---|
| `spellbook.enabled` | `false` | start `spellbook lsp` for the files you open, one server per project root |
| `spellbook.cmd` | `{ "spellbook", "lsp" }` | the program, when it is not on your PATH |
| `spellbook.conjure_holes` | `false` | after `:Spellbook new`, run conjure on the first hole (needs conjure on too) |
| `spellbook.hole_keys` | `{ next = "<Tab>", prev = "<S-Tab>" }` | after `:Spellbook new`, the keys between the opened file's holes (insert and select mode, that buffer only); `false` = no session |
| `spellbook.window` | `true` | `:Spellbook new` opens the spellbook window on a screen of 110 columns or more; `false` asks with Neovim's pickers, one input at a time |
| `fixes_first` | `true` | the code-action menu lists each server's quick fixes together, its preferred one first and the servers with a preferred fix before the others, then the rest (conjure's rewrites, other servers' refactors) in the servers' order, so another server's fix (Ruff's `Organize imports`) never sits between spellbook's two; `false` leaves Neovim's order (the servers' answers as they come) |

### What spellbook read, in Neovim

In a file where aggregates live (`model.toml`'s `roots`), `vim.lsp.buf.code_action()` offers
`Spellbook: what I read in Workout` wherever the cursor is. It shows the screen of [what was
read](#what-was-read), from the buffer as it is now, saved or not. In a file there that is not
an aggregate, the action is `Spellbook: why workout.rs is not read as an aggregate`, and picking
it says why ("holds two roots, Workout and Plan: keep one aggregate per file").

With sorcerer.nvim the screen opens in a float titled ` spellbook: what I read in Workout `:
the root, its fields, its owner, what it owns and refers to, and its public methods, then anything
spellbook could not understand under `problems:`, one line each as `Type.field: why`. `q` or
`<Esc>` closes it. The float is read-only: fix the code and ask again. The reason a file is not an
aggregate is said on the message line instead of a float.

In an aggregate's file the same menu first offers the next step, in the words of the lens above
the root (`Aggregate: 1 of 4 done · next: Persistence`; see
"[The next step, above the root](#the-next-step-above-the-root)"), then `what I read`, then the
other steps of its sequences in order with where each stands (`Aggregate: Service for Workout (step
3 of 4) · waits for step 2`), then each generator that takes a root and is in no sequence, in the
generator picker's order, such as `Spellbook: Verbs for Workout`. Picking a step opens [the spellbook window](#the-spellbook-window) on that generator with the root
given, as `:Spellbook new persistence root=Workout` does, so the tables are the first thing you
see. On a screen under 110 columns, or with `spellbook.window = false`, it asks the generator's
remaining prompts instead, the root filled in. A name two features share shows as the root input's
problem in the form. In VS Code, picking it (the lightbulb's step, the code lens, `ctrl+m b n`, or
Enter on a step of the [status view](#the-status-view-in-vs-code)) opens the Generate window on
that generator with the root given, or asks the remaining prompts one at a time when the window is
off or the server is older. A file that is not an aggregate offers no step.

With sorcerer.nvim 0.17 the code lens is on: Neovim draws it at the end of the root's line, and
running it (or picking the lightbulb's first line) does the next step. Before 0.17 no lens is
drawn, and the code action reaches the server, which shows the command line to run, opens the
file or the hole, runs the check or says the sentence.

`:Spellbook model` does the same for the file you are in. `:Spellbook model Workout` reads an
aggregate by name, from any file; write `workouts::Workout` when two features have a `Workout`.
A project with no `model.toml` gets the server's sentence on the message line.

### The spellbook window

`:Spellbook new [generator] [input=value…]` (`<leader>mg`) opens one window: the generators
across the top, the form and the plan side by side under them, and a key line at the bottom. The
key line lists only the keys that work on what the cursor is on.
It fills the screen but for a small margin, and so do the checklist, the full review and
`:Spellbook model`'s read-out: the same box, set by the editor's size alone, so nothing grows,
shrinks or moves as you work in one or go from one to the next.

```
╭ generators ─────────────────────────────────────────────────────────────────────────────────╮
│> cr                                                                                         │
│▸ crud       A whole resource from its fields: domain type, migration, …                     │
╰─────────────────────────────────────────────────────────────────────────────────────────────╯
╭ CRUD ──────────────────────────────────────────────────╮╭ preview ───────────────────────────╮
│Feature    projects ▾  new · will be created            ││+ src/features/projects/mod.rs     │
│Model      project                                      ││+ migrations/…_create_projects.sql │
│Plural     projects  follows model                      ││~ src/app.rs (+3 −0)                │
│Fields     Name   Kind       Points to  Unique  Optional││1 hole to fill                      │
│           title  text                  [x]     [ ]     ││                                    │
│           owner  reference                     [ ]     ││                                    │
│           + add a row (a)                              ││                                    │
│Page size  50                                           ││                                    │
│                                                        ││                                    │
│Problem: Choose what "owner" points to.                 ││                                    │
╰────────────────────────────────────────────────────────╯╰────────────────────────────────────╯
 i/Enter edit · c clear · Tab/h/l next cell · j/k row · a add a row · dd remove · C-s apply · …
```

- **Generators**, top: the project's generators, the ones you applied lately in this project
  first. That memory (`stdpath("state")/sorcerer/recent.json`) is a sort order only: a generator
  the project no longer has is not listed. Type on the `>` line to narrow the list by id, name or
  summary (`<C-n>`/`<C-p>` or the arrows move the `▸`); `<CR>` picks. Naming the generator skips
  this pane.
- **The form**, below left: what `spellbook.form` describes ([The form an editor
  draws](#the-form-an-editor-draws)), one line per input, its label left and its value right.
  Under the form is the focused field's help, or `Problem: <sentence>` when the focused row (else
  the input) has a problem.
- **The plan**, below right, made again 250 ms after each change, in the plan float's lines
  (`+ path (N lines)`, `~ path (+3 −1)`, the holes to fill). While an input has a problem (a
  required input empty, a row with no kind) or the plan stops, the preview shows that sentence
  instead, and `<C-s>` says it rather than applying. Nothing pops up while you type. A `<C-s>`
  pressed before the plan of your latest change has come waits for it; a change you make while it
  waits drops that `<C-s>`, so nothing is applied that you have not seen.

**Moving.** The cursor moves field to field, never a character at a time, and the field it is on
is highlighted. `<Tab>`/`<S-Tab>`, `j`/`k` and the arrows move between fields; `<S-Tab>` from the
first field goes to the generators.

**Filling a field.**

| field | keys |
|---|---|
| text (Model, a row's Name) | typing starts only on an explicit key, as in a normal buffer: `<CR>` or `i` types after the value (so does `A`), `c`, `cc` or `S` clears it and types; any other printable key does nothing. Arriving at a text cell that wants a value leaves it in normal mode, so press `i` or `<CR>`. `<CR>` or `<Tab>` keeps it and moves on, `<Esc>` keeps it and stays |
| menu (Feature, a row's Kind) | `<CR>`, `<Space>` or `i` opens `vim.ui.select`, each choice shown with its label (`reference: points to a row in another table`). Arriving at a menu by finishing the field before it opens it. With `allow_new` the last item is `new…`, which asks a name, and a new value shows `new · will be created`. A Kind cell shows its label's words before the `:` (`reference`); the text gets the value (`ref`) |
| suggested (a row's Points to) | `<CR>`, `<Space>` or `i` opens `vim.ui.select` over the part's suggestions (the features the project has) and `other…`, which asks for any other name. Arriving at an empty one opens it, so picking `reference` goes straight to it. With nothing to suggest it is a text cell |
| checkbox (Unique, Optional) | `<Space>` or `<CR>` toggles it. A pick in a row (Kind, Points to) moves on to the row's first checkbox that applies, so the row is finished where it is (`text` goes to Unique, `reference` to Optional) |
| tick box (a `picks` input) | `<Space>`, `x` or `<CR>` ticks or unticks it (see **Tick boxes** below) |
| `+ add a row` | `<CR>` or `a` adds a row and starts typing its Name at once |

**The fields table.** A list input is a table: a column per part, then a checkbox column per flag,
each headed by its label (`Name  Kind  Points to  Unique  Optional`). A cell that does not apply
to its row (`applies_when`: Points to on a text field, Unique on a reference) is blank and
skipped. `<Tab>`, `h`/`l` and the arrows move cell to cell, on to the next row's Name, then to
`+ add a row`, then to the next input; `j`/`k` move row to row. `a` anywhere in the table adds a
row and walks it: type the Name, `<CR>` opens Kind, picking `reference` opens Points to's picker, and
then the cursor waits on `+ add a row`, where `<CR>` adds the next one and `<Tab>` or `j` leaves
the table. Finishing an empty Name on a new row removes it and leaves the table. `dd` removes the
row under the cursor. A row with a problem has its Name underlined. Picking a kind clears a cell
that stops applying. A cell takes no `,`, `:` or `?` (they would split the comma text), and
leaving the form while typing keeps what you typed. Columns are as wide as their widest cell and change only when you finish a
cell; the cell you type in grows in place.

The table and the comma text are one value: the rows above are
`title:text:unique,owner:ref,notes:text?`, the same value `--set fields="…"` gives. A row edit
keeps, at the end of the text, any item the server did not read into a row.

**The tables.** When a generator asks for tables (`persistence`), the form shows them under a
Tables label: one line per table, its name first, then its columns as `name KIND` (the kind as the
pack's kinds table shows it) with `NULL` for one that may be empty and `→ table` for one that
points at another table. Lines wrap at the width of the form pane. A choice the rules could not
make alone, such as an owned value type (a `weight` kept as inline columns or in its own table),
has a line of its own with its current choice and a note beside it: `default · not reviewed ·
alternative: own table` until you pick, then `chosen`. Every row has such a note (`rule`,
`renamed`, `from the record`), shown in the help line when the cursor is on it. The last line says
which record the tables were seeded from (`workouts.workout.toml · current`), and why it was left
aside when it is stale or broken. Tab visits the names and the choices only. `i`, Enter or `c` on
a table or column name types a new name in the pack's `names` form (no comma or equals sign; Enter finishes), and
`u` puts back the name the rules propose: it drops the rename you gave, and on a row marked
`from the record` it sends the proposed name as a pair, so the record's rename no longer applies
and the row reads `rule` (typing the proposed name over a record's rename does the same). Enter on
a choice opens a menu of the alternatives. Picking `own table` removes the value's inline columns
from its holder and draws a table after it, named by the rule (`weights`); that table is renamed
on its own, as `Workout.entries.sets.weight#table=set_weights`, while the `…weight=table` pair
stays, and picking `inline columns` again drops that name. A pick is kept even when it is the
default, because picking marks the row reviewed. A name or a
choice the record gave is marked `from the record`; changing it here wins over the record. A
record change that no row takes any more (the name of a value's own table once you put it back
inline, a column the pack's conventions no longer make) is dropped rather than stopping the form,
and the last line names it (`from the record, dropped:
Workout.entries.sets.weight#table=set_weights`); the step's record leaves it out. A change you
give that names no row still stops.
Kinds and nullability cannot be changed here: change the code. Each change is sent with the form
as one `address=value` pair, and the preview is made again. If the model cannot be laid out as
tables (a reference to a root with no repository, say), the input's problem shows the reason and
no tables are drawn.

**Tick boxes.** An input that picks some items out of the model, such as the methods to write a
command for, is drawn as a column of boxes under its label. `[x]` is ticked, `[ ]` is not, and each
line ends with its state: `new` (not written yet), `left out` (you left it out last time, and the
record remembers that) or `made` (its file is there, so it is shown dimmed as `[-]` and cannot be
ticked). Move between boxes with `<Tab>`, `<S-Tab>`, `j` and `k`; `<Space>`, `x` or `<CR>` ticks or
unticks the one under the cursor. The plan beside the form follows each change. Unticking every
box writes nothing for that input.

```text
Methods   [x] add_entry(exercise)                 new
          [ ] log_set(entry, reps, weight)        left out
          [-] rename(name)                        made
```

**From the record.** When an input has no value from you and the server filled it from what the
project remembered (the record of the aggregate), the line ends with `from the record`. Change it
and the note goes. An input the generator does not ask for in this case, such as who may change a
root that belongs to one person, is not drawn at all.

An input you have not edited follows its default: `plural` shows `follows model` and changes as
you type the model. Once you type over it, your text stays, whatever the model becomes. The
`input=value` words of `:Spellbook new` count as typed. An input you empty (or set to `(none)`)
is sent empty: an optional one stays empty, over its default or its only choice, and a required
one shows `Label is missing`. The plan is made with every value the form shows, including the
ones spellbook filled in itself: a feature preselected because the file you were in lies under
it, a default.

`<C-s>` in the form, or `<CR>` in the preview, applies (step 4 below) and closes the window
(`<CR>` in the form edits, so applying has its own key there). The generator moves to the top of
the list once the apply is done (an apply spellbook stops does not move it). `<C-o>` opens the
plan in the full review float (every new file's text, every hunk) on top of the window: `<CR>`
there applies, `q` or `<Esc>` goes back to the form with everything you typed. `<Esc>` or `q` closes it, as does `:q` in any of its floats.

A generator input that names an aggregate (a root) is a menu whose choices read
`workouts · Workout`: the feature, then the name. It starts on the root of the file you are in,
when that file reads as an aggregate. Under the menu, dimmed, the window shows what spellbook read
of the chosen root: its fields, owner, owned types, references to other roots and public methods.
Those lines are not a field of the form; `Tab` and `j`/`k` pass over them. If the chosen file does
not read as an aggregate, the reason takes their place on the form's Problem line (for example
"holds two roots, Plan and Routine: keep one aggregate per file"), and the plan waits until you
pick another root.

### The status buffer

`:Spellbook status [Root]`, or `<leader>mm` (also `<leader>mbm`), opens one read-only buffer, `spellbook://status`, in a split along the bottom of the editor, 15 lines high. It shows where the steps of a root stand. From a file of a root it shows that root; from anywhere else it shows the root you worked on last. If a window already shows it, the command moves there.

```
workouts · Workout                                      2 of 4 steps done

  ✔ 1  Domain model   workout.rs · workout_test.rs
  ✔ 2  Persistence    workout_repo.rs · workout_rows.rs
  ◐ 3  Use cases      find_workout.rs · list_workouts.rs
         check not run
         refuse_log_set    log_set_workout_test.rs:219
  ○ 4  Routes and pages
         waits for step 3

  ⏎ open   r check   s switch   n new Aggregate root   R refresh   q close
```

Every sentence in it comes from spellbook (`spellbook.status`); the plugin only draws it. A hole that holds a step back is listed under the step, with its file and line. The keys work in this buffer only:

- `<CR>` on a step does what that step needs: opens its generator's form with the root filled in, opens the step's file (a step you do by hand), or says why there is nothing to do (a step that waits, or is done). A step that waits but whose tables were approved for the model as it was opens its form too (below). On a hole line it opens the hole's file at the placeholder, in the window you came from, and starts the hole session.
- `r` checks the step under the cursor (a hole line counts as its step). Earlier steps whose check has not run, or whose files changed, are checked first, skipping any with a hole still open; the run stops at the first failure. The step says `checking…` until the answer. A failed check's last lines (at most 40) are shown dimmed under the step until you check it again. Running a check runs your project's own command (such as `cargo test …`), so the editor does it only in a trusted project; in an untrusted one the step says how to trust it (`spellbook trust`).
- `s` lists every root with its mark, label and progress; pick one to show it.
- `n` opens the form that makes a new root. It is shown only when the project's sequence names a start.
- `R` asks again. `q` closes the window and keeps the buffer.

A field added to a stored root can break the build at the rows file the storage step owns (its
`from_rows` builds the root with a struct literal, which names every field): the domain model's
check then fails, and the storage step waits for it. The storage step still says what to do, under
`waits for step 1`:

```
  ○ 2  Persistence    workout_repo.rs · workout_rows.rs
         waits for step 1
         the model changed since its tables were approved (Set gained rpe): the files Persistence owns are written for the old model, which may be why step 1 no longer passes; run Persistence again (it stops on a file it creates that is already there: the pack's notes say what to do then)
```

The rows file's header and its `from_rows` say the same. `spellbook status` prints these lines too.

**In 0.14 running Persistence again on a stored root stops.** `<CR>` opens its form, but the plan
stops on the first file it creates that is already there, `ports/<root>_repo.rs` (`… is there
already; nothing was written`). Even past that file, its migration would be a second
create-tables migration. Until the pack writes the repository as an owned file, with a migration
for only what changed, bring the rows file, the migration and the repository's SQL up to date by
hand (the pack's README, "Known limits of the rows file", says which lines).

The buffer stays on its root while you save files of other roots; run the command from another root's file, or press `s`, to change root. It draws again after a save in the project, after any apply, after a check answers, and when the cursor enters it, and keeps the cursor on the same step. When every step is done the first line says so (`All 4 steps are done and checked: nothing left to do for Exercise.`), and `<CR>` on a step shows its finished sentence; `s`, `n`, `R` and `q` still work. A later edit to a file a step covers makes it partial again.

After an apply started here (`<CR>` or `n`), no file is opened and no hole session starts by itself: the cursor goes to the step that was applied, or to its first hole. In a trusted project a step that left no hole is checked at once. `:Spellbook new` no longer lists a sequence. The setting `spellbook.status = { position = "bottom" | "right" | "tab", size = 15 }` moves or resizes the window (`size` is lines for the bottom, columns for the right).

### Without the window

On a screen under 110 columns, with `spellbook.window = false`, or with a spellbook older than 0.9
(which has no `spellbook.form`), `:Spellbook new [generator] [input=value…]` takes five steps, with
Neovim's own pickers (`vim.ui.select`, `vim.ui.input`, so a picker plugin such as telescope or
snacks shows them):

1. **Pick the generator** (skipped when you named it): `Command — A command of a service, with
   its test`.
2. **Answer its inputs**, in order. An input you gave as `name=value` is not asked. An enum
   (`app`, `service`) offers what the project holds now (a `choices` list offers its values), and an enum with one choice takes it
   without asking; an enum with `allow_new` offers `new…` last, which asks a name, and asks the
   name straight away when the project has no choice yet (it never takes its one choice silently); an `ident`, `text` or `list` input is typed (a list as one line, its prompt
   giving the item syntax). An input with a `default` is asked with it already typed in the
   prompt, so you see what an empty answer keeps (`How many rows a page shows: 50`). An optional input offers `(skip)`, or an empty answer.
   Tick boxes (a `picks` input) are drawn only in the window: here, give the ticked names with
   `name=a,b` (`methods=add_entry,log_set`).
3. **Read the plan** in a float: each file as `+ path (N lines)`, `= path (exists, skipped)` or,
   for a region the plan refreshes, `~ path (region modules: +1 −0)`,
   how many holes there are to fill, then each new file's text coloured as its
   language (the tree-sitter parser you have for it; a language with none stays plain), each
   placeholder underlined (`SorcererHolePlaceholder`). Nothing is written yet. `<CR>` applies; `q` or `<Esc>` cancels. If the
   plan stops on an input (say a `service` that is not there), you are asked that input once
   more with the choices.
4. **Apply** (the window's `<CR>` too). The server writes the new files, never over one that is
   there, and every changed file you do not have open. A changed file you have open gets the edit
   in its buffer (one `u` takes it back), and the plugin saves that buffer when it had no unsaved
   edits before, so the project builds at once. A buffer with edits of yours is left modified and
   named: `spellbook: wrote 26 files · changed 10 files · app.rs has unsaved edits: save it to
   build`. Then the server opens the first file at its first hole, and puts a **hole mark** on
   each hole's placeholder (just the placeholder, not the line): an Information diagnostic from
   source `spellbook`, code `hole`,
   saying `handle (block): its first case, from the test file beside it`. The diagnostics list
   is the hole list, and `]d` walks it.
5. **Fill the holes, like snippet placeholders.** You land on the first placeholder selected
   (select mode): type and it is replaced. `<Tab>` moves to the next hole of that file, `<S-Tab>`
   back, and the message line says where you are: `hole 1 of 3 · field: its first input · type
   to replace · <Tab> next · <leader>mn conjure` (the conjure part when conjure is on; the last
   hole says `<Tab> done`). A hole grows with what you type, so `<S-Tab>` selects your whole
   answer again, and a placeholder you have not reached stays code that parses. `<Tab>` on the
   last hole ends the session, and so does closing the buffer: `spellbook: holes done`, or
   `spellbook: holes done · 1 more in command__test.py, marked (]d)` when a hole sits in another
   file (that one you fill by its mark). The keys are that buffer's own, in insert and select
   mode only, for the session's length: normal-mode `<Tab>` and your global maps (a completion
   plugin's `<Tab>`) are never touched, and a buffer-local map you had on them is put back.
   `spellbook.hole_keys` sets them; `false` means no session, and then the end line reads
   `N holes, marked; ]d walks them`. The marks go when you save the file with the placeholder
   replaced (the server looks at the file on disk when you open or save it, not at each
   keystroke). With conjure installed and on, a hole's line offers *Conjure here* like any line
   in a function (`<leader>mn`), and conjure's change, mark, Undo and Try harder apply as they do
   anywhere. With `conjure_holes = true` the plugin runs conjure on the first hole for you and
   starts no session.
   Spellbook never calls a model itself.

An untrusted project (one whose own config sets a provider `runner` or `url`, or a grammar of its
own) gets no marks, and says `spellbook: this project is not trusted; run "spellbook trust" in it`
once a session when you open or save a file; every command answers the same sentence. The command line trusts the directory you run it in, as scry's does: `spellbook check` in a cloned repository builds that repository's own grammar first.
`:checkhealth sorcerer` has a spellbook section when it is enabled.

### Fixes in Neovim

`vim.lsp.buf.code_action()` on a finding's line lists `spellbook: Use a port the service has`
(preferred) and `spellbook: Add a port and use it` first, above conjure's **Conjure here**: Neovim
lists the servers' actions in whatever order the servers answer, so the plugin wraps `vim.ui.select`
for the code-action menu (again whenever a server attaches, after a picker plugin has put its own
in place) and puts the quick fixes first, each server's together (`fixes_first = false` turns this off). `<leader>mf` runs the first one without the
menu, and `:Spellbook fix [input=value…]` is the command form (the `input=value` words answer inputs
the finding does not settle). A modified buffer is refused: `spellbook: save close_table.py first; a
fix is planned against the file on disk`. Otherwise it asks only what the finding leaves open (with
`vim.ui.select` or `vim.ui.input`), then shows the plan in the same float as `:Spellbook new`,
titled `spellbook: fix commands-use-ports · Use a port the service has · 2 files changed · app
bistro, unit close_table (from the finding)`. A changed file is `~ path (+3 −1)` and its hunks
follow, `+` lines in `DiffAdd` and `-` lines in `DiffDelete`; a new file is `+ path` with its text,
as in `new`. `<CR>` applies. The changed files land through the server's own `workspace/applyEdit`
(Neovim's default handler): one `u` in each buffer takes the fix back, and the buffers stay
modified until you save them (`:wa`); the new files are written, and the end line says
`spellbook: fixed commands-use-ports in close_table.py · changed 2 files · wrote 4 files`. A
changed file no window shows is named, since the edit left it modified in a hidden buffer:
`· changed 2 files · close_table__test.py not shown, unsaved` (at most three names, then `and N
more`). The end line ends with
`· 2 holes, marked; ]d walks them` after a fix that leaves holes when no session runs. When a hole
session starts (as after `new`), the end line is said first and the hole's message follows on the
message line (`:messages` keeps the end line). The session walks only the holes this fix wrote: a
fix that writes none (in the Python demo, both port fixes) leaves you in your
file in normal mode, even when a file it changed still has holes from an earlier generator (they
stay marked; `]d` walks them). Typing in the file since the plan applies nothing and says so.

### Tests in Neovim

`<leader>mt` runs the tests for the code under the cursor, `<leader>mT` the file's tests,
`<leader>mj` goes to the tests and back (a list when there are several; a test file not there yet
opens as a new buffer), and `<leader>mr` shows or hides the results (the same four are under
`<leader>mb` too: `bt`, `bT`, `bj`, `br`). The results are the `spellbook://tests` buffer in a
split along the bottom, drawn as the run goes: the runner's lines as they come, then the results.
`<CR>` goes to the line's place, `r` runs the last run again, `f` the failures only, `x` stops
the run and `q` closes the window; long output is folded, never cut. `:Spellbook test
[here|file|all|last|failed|stop|results|quickfix]` does the same from the command line
(`quickfix` fills the quickfix list from the failures). The buffer is saved before a run
(`save_before_test = true`, a spellbook setting of the plugin). Colours link to your colour
scheme's diagnostic groups (`SorcererTestPassed`, `SorcererTestFailed`, … to override).

## In VS Code

The **Sorcerer Tools** extension (`sorcererdev.sorcerer-tools`, which replaces the Spellbook extension
`sorcererdev.spellbook`) does what the Neovim plugin does. Install it from the Marketplace
(`code --install-extension sorcererdev.sorcerer-tools`; forks get it from Open VSX) and the program
with `sorcerer-spellbook-installer` or `cargo install sorcerer-spellbook`. The extension finds
`spellbook` as it finds scry and conjure (the `sorcerer.spellbook.path` user setting, then `PATH`,
`~/.cargo/bin`, `~/.local/bin`, then the one it downloaded); with none it starts no spellbook and
says nothing, unless `sorcerer.spellbook.enabled` is `on`, when it offers to download it (see
[Editors](editor.md#vs-code)). It starts one `spellbook lsp` per workspace folder; the server's log
is the Output channel **Spellbook**.

`ctrl+m g` (or `ctrl+m b g`, or **spellbook: Generate…** in the Command Palette) runs the same steps as `:Spellbook new`
in the folder of the file you are in (with no file open and several folders, it asks which). It
opens the **Generate** window, a tab in the editor area:

```
CRUD  change                                                │ + src/features/projects/mod.rs (12 lines)
Feature   [projects        ▾]  new · will be created        │ + migrations/…_create_projects.sql (9 lines)
Model     [project          ]                               │ ~ src/app.rs (+3 −0)
Plural    [projects         ]  follows model                │ 1 hole to fill
Fields    Name      Kind      Points to  Unique Optional    │
          [title  ] [text ▾]             [x]    [ ]  Remove │ [Apply]
          [owner  ] [ref  ▾]  [users  ]  [ ]    [ ]  Remove │
          Add a row                                         │
                                                            │
The fields each task has, one per row.                      │
```

1. **Pick the generator.** The window opens on the project's generators, the ones you applied
   lately in this workspace first (a sort order only, kept per workspace; a generator the project
   no longer has is not listed). Type to narrow the list by id, name or summary; `Enter` picks
   the first, a click picks any. A sequence is not in the list: see where a root stands in the
   [status view](#the-status-view-in-vs-code), which also runs the checks. Once picked, the list
   is hidden; **change** brings it back.
2. **Fill the form**, as in "[The form an editor draws](#the-form-an-editor-draws)": one row per
   input, its label left, its control right, grey words after it (`follows model`, `new · will be
   created`, `from the record`, `(empty)`), and under the form the focused input's help, or
   `Problem: <sentence>` when it has one. A text input is a text box; an enum is a menu (optional
   ones start with `(none)`; with `allow_new` the last item is `new…`, which turns the menu into a
   text box for the new name until you leave it). A root menu lists `workouts · Workout` and,
   dimmed under it, what spellbook read of the chosen root. A list is a **table**, a row for each
   item: a column for each part (a menu when the part takes a lookup table's keys, a text box
   otherwise, with the words it suggests offered as you type), then a tick box for each flag
   (`Unique`, `Optional`), then **Remove**; **Add a row** adds a blank row after the last. A cell
   that does not apply to its row (`Points to` for a field that is not a reference) is empty and
   Tab skips it, and a row with a problem has its name underlined, the problem on hover and as the
   help line while the table has the focus. **Tick boxes** over a root's items show each item's
   state (`new`, `left out`, `made`); a made item is ticked and cannot be changed. A **tables**
   input shows the record the names came from, then each table with its columns: every name is a
   text box, and a name you renamed (or the record gave) has **put back**, which returns the name
   the rules propose (typing that name back does the same); a value that may stay inline or have
   its own table has a menu for the judgement, and choosing `inline` forgets the name you gave
   its table. A name the tables cannot take (not snake_case, or another table's) is refused with
   its sentence and not kept: the box keeps what you typed, while the form and the plan keep the
   last name spellbook took (each letter is an edit, so typing `workouts` where `workouts` is
   another table's name leaves `workout`). Each change is one edit sent to spellbook, which
   writes the comma text, so a row it could not read stays as you typed it. Tab moves between the
   inputs. A value you have not typed follows its default; an input you empty is sent empty.
3. **Read the plan**, beside the form (under it when the tab is narrower than 900 pixels), made
   again 250 ms after each change: each file as `+ path (31 lines)`, `~ path (+3 −1)` or `= path
   (exists, skipped)`, then `1 hole to fill`; or the sentence the plan stops with while an input
   has a problem. A click on a file shows it in the column beside: a new file as a read-only
   preview coloured as its language, a changed one as VS Code's diff; once the plan is made
   again, those tabs close (click the file again to see the new text). **Apply** (or `ctrl+s`,
   `cmd+s` on macOS, while the window is the active tab) applies the plan of what the form shows:
   pressed before that plan has come, it waits for it, and a change you make meanwhile drops it.
   Spellbook keeps a plan ten minutes; when the plan stops, or Apply finds it gone (or a planned
   file changed since), the sentence is shown with **Make the plan again**. That button, or
   Apply's key, asks for the plan again without changing an input, and shows it: nothing is
   written until you apply the new plan. An Apply pressed before a plan that then stops writes
   nothing, and the sentence is shown. `Esc` closes the window and writes nothing, unless
   Apply is already writing: then the files are written and step 4 runs as if the window had
   stayed open (a file the apply refused is said in a warning). Hidden behind another tab and shown again, the
   window comes back as you left it.
4. **Apply.** The server writes the files, opens the first at its first hole and puts the hole
   marks in Problems (Information, source `spellbook`, code `hole`). The status bar says
   `spellbook: wrote 2 files`; when a hole session follows (step 5) the session's line says the
   holes, otherwise the end line goes on `· 3 holes, marked (Problems)`, or
   `· ctrl+m n to conjure the first` when conjure runs too: a hole's line offers **Conjure here** like any line in
   a function. With `sorcerer.spellbook.conjureHoles` on, the extension runs conjure on the first hole for
   you, and no hole session starts.
5. **Fill the holes, like snippet placeholders.** The opened file's holes become VS Code's own
   snippet placeholders: the first is selected, typing replaces it, `Tab` moves to the next hole
   and `Shift+Tab` back, `Esc` leaves. These are VS Code's snippet keys, so a binding you gave
   them is kept. A hole grows with what you type. The status bar says where you are: `hole 1 of
   3 · field: its first input · type to replace · Tab next · ctrl+m n conjure` (the conjure part
   when conjure runs too; the last hole says `Tab done`). Moving out of every hole
   (`Tab` on the last, a click elsewhere) ends the session: `spellbook: holes done`, or
   `spellbook: holes done · 1 more in cancel_table__test.py (Problems)` when another file has
   holes (fill that one by its marks). The file shows as changed as soon as the session starts,
   although its text is what was written; save when the holes are filled, which is also when
   their marks go. `sorcerer.spellbook.holeSession` off gives the end line instead
   (`3 holes, marked (Problems)`).

The command also takes arguments, so a keybinding can skip questions:
`{ "key": "ctrl+alt+g", "command": "spellbook.new", "args": { "generator": "command", "inputs":
{ "service": "booking" } } }` opens the window on that generator, with those inputs typed.

**Without the window.** With `sorcerer.spellbook.window` off (it is on by default), or with a
spellbook older than 0.17 (one that does not answer `spellbook.formEdit`), the steps are asked one
at a time, as before the window:

1. **Pick the generator** in a quick pick, its summary beside it.
2. **Answer its inputs**, in order: an enum in a quick pick (one choice taken without asking, an
   optional one offers `(skip)`), an `ident`, `text` or `list` input in an input box (a list as one
   line, `name:text,price:int`, its prompt giving the item syntax; a bad item is asked once more; an
   input with a `default` starts with it typed in the box). `Esc` anywhere
   cancels, and nothing is said. An input taken without asking is named in the plan's title, so
   you see what was picked for you: `· app bistro, service booking (the only choices)`.
3. **Read the plan.** Each new file opens as a read-only preview, coloured as its language by
   VS Code itself, and over it a quick pick titled `spellbook: command · 2 files · 3 holes to
   fill` holds **Apply**, **Cancel** and the file list (`+ path`, `31 lines`; `= path`, `exists,
   skipped`). Moving onto a file with the arrows shows it; you can click into the preview to
   scroll, and the pick stays. **Apply** writes; **Cancel** or `Esc` writes nothing. Either way
   the previews close. If the plan stops on an input, you are asked it once more.

A fix (`ctrl+m f`) and **Sync regions** always ask this way: a fix asks only what its finding
does not settle.

In a file where aggregates live, the lightbulb offers `Spellbook: what I read in Workout`
(or `Spellbook: why workout.rs is not read as an aggregate`). Picking it shows what was read as
a read-only document beside the code (titled `what spellbook read in Workout`), the screen's
lines and then `problems:` with each problem on a line of its own in the warning colour; a file
that is not an aggregate says why in a message. **Spellbook: Show what spellbook read in this
file** in the Command Palette asks about the file you are in.

The next step is drawn above the root's type as a code lens, as in
"[The next step, above the root](#the-next-step-above-the-root)", and the lightbulb lists the
sequence's steps after `what I read`, the next one first. VS Code draws the lens by itself
whenever the server offers one; with the 0.17 extension a click on it does the step, and with an
older extension the server answers the click (it shows the command line to run, opens the file or
the hole, or says the sentence). Pick the lens or the lightbulb's first line, or press `ctrl+m b n`
(**spellbook: Next step**, for the root of the file you are in), to run the next step; in a
terminal, `spellbook status` says the same.

What the next step does, in VS Code:

- a **form** opens the Generate window on the generator with the root given (nothing else asked
  of the root; the plan's notes, such as `This starts Aggregate: 4 steps…`, show with the plan),
  or, with the window off or an older server, asks the remaining prompts as **spellbook:
  Generate…** does; after the apply the first hole's file opens and becomes a hole session when
  the setting is on;
- a **hole** opens its file with the placeholder selected; a **file** opens the file; the `steps`
  lens (and a finished root) shows the root in the status view; a **check** runs the step's check
  (only in a trusted project); a **sentence** is shown in the status bar;
- when the form you started here leaves holes, spellbook remembers the step (per folder and
  root). The first save of one of the step's hole files (none of them left unsaved) after which the next
  step is that step's check runs the check, once, and forgets it. If the next step moves on (you did the rest by hand) or points at a hole of
  another step, it is forgotten without running anything. A save of any other file never runs a
  check, and an apply that leaves no hole runs the check at once.

The generator pick of **spellbook: Generate…** says where a generator stands in a sequence
(`Aggregate step 2`, or `starts Aggregate (4 steps)`) after its summary.

`ctrl+m b k` (or **spellbook: Check the project's rules**) runs `spellbook check --json` in the folder's root and puts
the findings in Problems, each on its line with VS Code's error, warning or hint squiggle (source
`spellbook`, the rule's id as its code); Problems opens when there are any, else the status bar
says `spellbook: conventions hold`. Each run replaces the last. The files you have open show their
findings through the server (on open and save), so Check leaves them out and a finding is listed
once. A check that could not run (exit 2) says why: `spellbook: check could not run: …`.

The looks: a hole's mark draws a `◇` in the gutter, a blue tick in the overview ruler, and its
placeholder tinted as VS Code tints a snippet's tab stop (the theme's
`editor.snippetTabstopHighlightBackground`); the plan preview's placeholders have the same tint. A
rule finding has a `≡` in the gutter, in its severity's colour, beside VS Code's own squiggle. A
conjured change is the green `✦` conjure draws. Scry's findings have their own icons (see
[Editors](editor.md#vs-code)).

`ctrl+m b h` (**spellbook: List holes**) runs `spellbook holes --json` in the folder's root and
lists the holes still open in a picker (`field · src/a.py:3 · its first input`); the one you
pick opens at its line. `ctrl+m b s` is **spellbook: Sync regions**, and `ctrl+m u` undoes the
last change when spellbook made it (VS Code's own undo in each file the plan changed, while it is
still that file's last edit; see [Editors](editor.md#keys)).

The chords work while the cursor is in an editor (`when: editorTextFocus`); `ctrl+m m` and
`ctrl+m b m` work anywhere but the integrated terminal. In the terminal `ctrl+m` is Enter, sent
to the shell. On macOS `ctrl` is the Control key. On Windows and Linux `ctrl+m` is
VS Code's own "Toggle Tab Key Moves Focus", which it no longer does as the first key of a chord;
to keep it, or for other keys, rebind in Keyboard Shortcuts or `keybindings.json`, for example
`{ "key": "ctrl+alt+n", "command": "spellbook.new", "when": "editorTextFocus" }`.

An untrusted project says the server's sentence (`run "spellbook trust" in it`) as a warning;
run `spellbook trust` in a terminal in the project. `[spellbook] enabled = false` reads the same
way. `spellbook doctor` is the command line's; the extension has no doctor of its own.

| setting | default | what it does |
|---|---|---|
| `sorcerer.spellbook.enabled` | `"whenInstalled"` | start spellbook when its program is found; `"on"`: also offer the download when it is not; `"off"`: never |
| `sorcerer.spellbook.path` | `""` | the `spellbook` binary, from your user settings only (not in Restricted Mode) |
| `sorcerer.spellbook.window` | `true` | **spellbook: Generate…** and a status step open the Generate window; off: the questions come one at a time as quick picks |
| `sorcerer.spellbook.conjureHoles` | `false` | after **Spellbook: New**, run conjure on the first hole (needs conjure running) |
| `sorcerer.spellbook.holeSession` | `true` | after **Spellbook: New**, the opened file's holes as snippet placeholders; off: only marked |
| `sorcerer.spellbook.saveBeforeTest` | `true` | save the file before a test run (see [Tests in VS Code](#tests-in-vs-code)) |

Each setting is still read under its old name (`spellbook.path`, `spellbook.conjureHoles`,
`spellbook.holeSession`, `spellbook.saveBeforeTest`) while the new one is unset.

### The status view in VS Code

`ctrl+m m` (also `ctrl+m b m`, or **sorcerer: Show the spellbook status**) opens the **Spellbook
status** view in the **Sorcerer** side bar, the icon in the activity bar that also holds the
[Lackey task](lackey.md#the-task-view) view. It is the counterpart of
[the status buffer](#the-status-buffer): from a file of a root it shows that root, from anywhere
else the root you worked on last. Every sentence in it is spellbook's (`spellbook.status`); the
extension only draws it. The view is there only while spellbook runs in the window (see
`sorcerer.spellbook.enabled`); otherwise `ctrl+m m` says why it does not.

The view's title is the root (`workouts · Workout`) and, beside it, the headline (`2 of 4 steps
done`). Under it:

- a **step** is a row `3 Use cases` with its files beside it, and an icon: a tick for done, a half
  circle for started, an empty circle for not started or waiting, a spinning arrow while its check
  runs. With several sequences each has a row of its own, with its steps under it;
- under a step, dimmed, its notes (`check not run`, `waits for step 3`); then each hole that holds
  it back, with its file and line; then, once a check of the step failed, a folded **check
  failed** row holding the check's last lines (the server keeps at most 40), until you check the
  step again;
- a sentence about the root as a whole (its record does not read, a sequence does not load, or
  the project has no root yet) is the first row, with a warning icon.

A click, or `Enter`, does what the server says Enter does on that row: on a step, the generator's
form with the root filled in (the Generate window, as **spellbook: Generate…** opens it, on that
generator with the root given; quick picks without the window), the step's file for a step you do by hand, or a sentence in the status bar for four
seconds (a step that waits, or is done); on a hole, its file with the placeholder selected. After
an apply started here no file is opened and no hole session starts by itself: the focus comes
back to the view (also when you close the window without applying), the selection goes to the
step that was applied, or to its first hole, and in a trusted project a step that left no
hole is checked at once. When the keyboard focus is in the view, these single keys work:

| key | does |
|---|---|
| `Enter` | open the focused step or hole, as a click (the tree's own `Enter`: it also selects the row) |
| `r` | check the step of the **selected** row: the one you last clicked or pressed `Enter` on, or the step an apply started here selected. The arrow keys move only the focus outline, not the selection, so after moving with them press `Enter` first, or use the row's button; with no row selected `r` does nothing. A note or hole counts as its step. Earlier steps whose check has not run, or whose files changed, are checked first, skipping any with a hole still open; the run stops at the first failure. In a project you have not trusted (`spellbook trust`) the check does not run, and the server's sentence is shown as a warning |
| `s` | pick another root from the list, each with its mark, label and progress (the button in the title bar) |
| `n` | the form that makes a new root, when the project's sequence names a start (the `+` button in the title bar) |
| `Shift+R` | ask again (the title bar's refresh button) |

These keys act only while the view has the focus, and then they win over the tree's own
type-to-find: you cannot type `r`, `s` or `n` to jump to a row starting with that letter (the
Neovim buffer makes the same trade). Click into the view and use the arrow keys instead. In the
view's find box the letters type as usual.

The view stays on its root while you save files of other roots; run **Show the spellbook status**
from another root's file, or press `s`, to change root. It asks again 300 ms after a save in the
folder (once the view is on screen), after any generate that writes files, after a check answers,
and when the view comes on screen, and keeps the selection on the same step. A later edit to a file
a step covers makes it partial again. With more than one workspace folder, it shows the folder of
the file you are in.

### Fixes in VS Code

On a finding's line the lightbulb (or `ctrl+.`) offers `spellbook: Use a port the service has`
(preferred) and `spellbook: Add a port and use it`, in the menu's Quick Fix group, above conjure's
rewrites (VS Code orders by the actions' kind and puts a preferred fix first); `ctrl+m f` (**spellbook: Fix this**) runs the
preferred one without the menu (on a line with no spellbook fix, the line's preferred quick fix of
another server; `ctrl+m b f`, **spellbook: Fix**, runs only spellbook's). A buffer with unsaved changes is refused:
`spellbook: save close_table.py first; a fix is planned against the file on disk`. Otherwise it
asks only what the finding does not settle (a quick pick, `Esc` cancels), then shows the plan under
a title such as `spellbook: fix commands-use-ports · Use a port the service has · 2 files changed
· 0 holes to fill · app bistro, unit close_table (from the finding)`. A changed file is `~ path
(+3 −1)`; moving onto it opens VS Code's diff view (the file on disk against the plan, read only);
a new file is `+ path` and opens as in New. **Apply** changes the open files in the editor (one
`ctrl+z` per file takes the fix back; they stay unsaved until you save) and writes the new ones;
the status bar says `spellbook: fixed commands-use-ports in close_table.py · changed 2 files`, and
`· wrote 4 files · 2 holes, marked` when the fix leaves holes and no hole session starts (a session
starts as after New, and its own line says the holes). A changed file no tab shows is named, since
the edit left it unsaved out of sight: `· close_table__test.py not shown, unsaved` (at most three
names).

### Tests in VS Code

`ctrl+m t` (Spellbook: Test here) runs the tests for the code under the cursor, `ctrl+m shift+t`
the file's tests, `ctrl+m j` goes to the tests and back (a quick pick when there are several; a
test file not there yet opens as a new, unsaved document), and `ctrl+m r` shows or hides the
results (also `ctrl+m b t`, `ctrl+m b shift+t`, `ctrl+m b j`, `ctrl+m b r`). The palette adds
Test the project, Test again, Test the failed tests again and Stop the tests. The results are
a read-only document beside the code, drawn as the run goes, coloured with your theme's testing
colours, each place a link and long output folded. Failures are in the Problems panel. The file is
saved first (`sorcerer.spellbook.saveBeforeTest`, on by default).

The last line of the results lists the keys, and they work while the cursor is in the results:
`enter` goes to the place of the line (as a click on its link does), `r` runs the last run again,
`f` the failures only, `x` stops the run and `q` closes the document. Test again, Test the failed
tests again, Stop the tests and Go to the place of the line are also buttons in the document's title bar (`q` has none). These keys are plain letters, so
they act only in the results document; elsewhere nothing changes (`ctrl+m r` still shows or
hides the results).

## The files it writes

Besides the files you ask for by name, `.sorcerer/spellbook/baseline.toml` when you run `spellbook
check --baseline`, and a pack's `.sorcerer/` files and `.sorcerer/pack.toml` when you run `spellbook
init --pack`, the records of the aggregates it laid tables out for and the list of the files it
owns (below), spellbook writes only its own state under `.sorcerer/state/spellbook/`, and the last
test run under `.sorcerer/state/tests/last.json` (what ran, why those tests, each result and the
whole output; any tool that runs the tests writes it):

| file | what it holds |
|---|---|
| `generations.jsonl` | one line per generation applied: its id, time, generator, inputs, files and holes (each file `{ "path", "lines", "status", "units" }`, where `units` is `[{ "name", "fingerprint", "tokens" }]`, the units the generation wrote whole: every unit of a new file; in a changed file, each unit it added whole (a crud adding four more `impl From<…> for AppError` to a file that has four records the four new ones), and each unit an earlier generation wrote that it grew while nobody had edited it; none for a fix. `tokens` is a fingerprint of the unit's tokens alone, which `cargo fmt` and other formatters do not change. scry leaves a unit out of review while its name and either fingerprint are still these. A line from before spellbook kept units has no `units`, and one from before it kept token fingerprints has no `tokens`), and for a fix `"fix": { "rule", "file", "line", "fingerprint", "index" }` and `"changed": [{ "path", "added", "removed", "region" }]` (`region` when an owned region rewrote the file; a `spellbook sync` is a line whose generator is `"sync"`; each line has `"version": 1`) |
| `holes.json` | every hole a generation left, open or filled (a filled one opens again when its placeholder comes back), `{"version": 1, "data": {"holes": [...]}}`, refreshed by `new` and `holes` |
| `timestamp` | one line, the last `{= timestamp =}` spellbook gave a generation it applied (`20261128185719`), so the next one is later; delete it and the next is the clock's time again |
| `report.json` | the findings of the last check (a baselined one with `"existing": true`), `{"version": 1, "data": {"checked": …, "findings": [...]}}`: rewritten whole by `spellbook check`, a file at a time by the editor's server |

**Owned files.** `.sorcerer/spellbook/owned.toml` lists the files spellbook owns (see [Owned
files](#owned-files)), one table per path, written by the plan that creates or takes over a
file, and committed with the code (a fresh clone could not sync without it):

```toml
# The files spellbook owns. `spellbook sync` (and a save in the editor) writes each again, whole,
# from its generator's template and these inputs. Commit this file. To take a file back, remove
# its entry and the file's first line.

["src/features/workouts/adapters/workout_rows.rs"]
generator = "persistence"
inputs    = { root = "Workout", tables = "Workout.entries.sets.weight=table" }
```

It is read strictly (any other key is refused), and an older spellbook refuses a generator with
`owned = true` with its unknown-key sentence.

**Records.** A step that reads an aggregate (a generator with a root input, such as
`persistence`) keeps a record of it, planned with the step's files (see "A tables input"),
committed with the code, one file per aggregate:
`.sorcerer/spellbook/records/<feature>.<root>.toml` (`workouts.workout.toml`). It remembers what
the code cannot say:

```toml
# Written by spellbook when a step runs for Workout. Commit it.
# It remembers what the code cannot say. The project, not this file, decides what is done.
root    = "Workout"
feature = "workouts"
shared  = false

[shape]
lines = [
  "Entry.exercise: ExerciseId",
  "Entry.sets: Vec<Set>",
  "Set.reps: u32",
  …
]

[tables]
changes = ["Workout.entries.sets.weight=table"]
[[tables.layout]]
name    = "workouts"
address = "Workout"
columns = [
  { name = "id", address = "Workout#id", kind = "ref", role = "id" },
  { name = "notes", address = "Workout.notes", kind = "text", nullable = true, role = "value" },
  …
]

[steps.persistence]
at    = "2026-11-30T19:02:11-05:00"
files = [
  "migrations/20261130190211_create_workouts.sql",
  …
]

[checks.aggregate.persistence]
result  = "passed"
at      = "2026-12-01T06:12:03+00:00"
command = ["cargo", "test", "--lib", "features::workouts::adapters"]
covers  = "sha256:…"
files   = [
  "src/features/workouts/domain/workout.rs",
  …
]
each    = { "src/features/workouts/domain/workout.rs" = "sha256:…", … }
```

- `[shape]` is the model as one sorted line per field and per enum variant, readable in a diff:
  the model the tables were approved for. A step without a tables input keeps the shape and the
  tables as they were, so tables approved for an earlier model never pass for current; a record
  without tables takes the model's shape now.
- `[tables]` holds the changes you approved and the tables in full; other aggregates read it to
  point a reference at this root's table (the record of the root in the reference's feature)
  and to keep their table names apart. A record whose aggregate is no longer in the project (its
  feature folder was moved or renamed) is left out of both; delete it when you are sure.
- `[steps.<generator>]` says when the step last ran and which files it created, over all its
  runs (a run that skips files already there keeps the list the first run made).
- `[choices.<input>]` keeps what a `remember = true` input was told (see [Inputs over a root's
  lists](#inputs-over-a-roots-lists)): `value = "any-signed-in"` for a plain input, `left_out =
  ["add_entry"]` for tick boxes (the offered items left unticked). A step writes its own inputs'
  choices and keeps the others'. An older spellbook refuses a record that has `[choices]` (its keys
  are strict), so update the program before the pack's records.
- `shared` (after `feature`) is copied from the model on every write: `true` for a root with no
  owner field in any wrapper. A rule's `except_written_for = "shared"` reads it, confirmed
  against the model read now; a record from before it has none.
- `[checks.<sequence>.<key>]` is a step's last check in that sequence (see "Sequences"), keyed
  by the step's generator, or by its `id` for a step done by hand (`[checks.aggregate.domain-model]`):
  `result` (`passed` or `failed`), `at`, the `command` that ran (filled, one argument each),
  `covers` (`sha256:` over the covered files' paths and what each read as: its text, missing, or
  not text), those `files`, and `each`, every covered file's own fingerprint, so the checklist
  can name the file that changed. A check writes it, making the record when there is none; a
  step keeps it. The output is never kept. A record without `each` (written by 0.11) still
  reads; a spellbook older than 0.12 refuses a record that has one (its keys are strict), so
  update the program before you commit the records.

The record never says what is done: the project does. It only seeds the next proposal, and
only while its shape is the model's now. When the shape has changed the record is ignored and the
form says what changed (`record from an earlier shape (Set gained rpe): the tables are proposed
afresh`). Deleted, it is written again on the next step, and the window asks again for what it
had remembered. Keys are strict: a key it does not know is refused, naming the file and the key.
So is a change that is not `address=value` (or names a row twice), and a record whose `root` and
`feature` are not the ones its file is named for (a copied record), so it never speaks for another
aggregate. Such a record is `broken`: the form says why, and a step stops until you fix it.

## Settings

`[spellbook]` in `.sorcerer/config.toml` has three keys, `enabled`, `exclude` and `sync_on_save`, and
one table, `[spellbook.rules]`; see
[Configuration](configuration.md). With `enabled = false` the command line (everything but
`trust` and `doctor`) says `spellbook is off in this project ([spellbook] enabled = false)` and
exits 2, and the editor server shows no marks and answers commands with that sentence.

## What is coming

The rest of milestone 2 brings `missing` rules, `ast` queries, and keeping a project in step with
the pack it was copied from.
Milestone 3 brings suggestions: a convention noticed in your code, written as a draft generator or
rule, first by counting and then, if you want it, with Jev. Nothing in spellbook costs anything
until then, and the model parts stay optional.
