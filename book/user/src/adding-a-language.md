# Adding a language

[Languages](languages.md) lists the languages sorcerer ships and what each tool does in each.
Any other language with a tree-sitter grammar can be added with two files and no code:
the engine knows no language, it reads them.

Say your project has Gleam. Write `.sorcerer/languages/gleam/language.toml`:

```toml
# Which files are Gleam.
files = ["**/*.gleam"]
# The grammar: fetched at this commit, compiled once into your cache, and loaded when a
# tool needs it. You need a C compiler (see below).
grammar = { git = "https://github.com/gleam-lang/tree-sitter-gleam", rev = "<a commit>" }
comment = "//"
```

Then write a `queries/tags.scm` in `.sorcerer/languages/gleam/queries/` that captures its
functions and types as `@definition.function` and `@definition.type`, each with its `@name`
(a grammar that ships a `tags.scm` can be copied as it is). That is enough: tools find the
*units* of a Gleam file (its functions and types), which is what scry reads and reports on. The shipped languages' folders are the worked examples: copy the nearest one.

A language whose queries capture no unit (no `@definition.function`, `@definition.class` and the
like: a config format such as TOML, a markup language such as Markdown) still has its comments,
`spellbook check` rules, generators and owned regions, but it is not reviewed: scry leaves its
files out (`no units` in the run log) and conjure does not run in them, and neither loads its
grammar, so editing a README costs nothing and downloads nothing.

The grammars of the languages sorcerer ships come prebuilt: the first time any of the four tools
(scry, conjure, spellbook or lackey) needs one, it downloads the file for your platform from the
release of its own version on GitHub, checks its SHA-256 against the release's checksum, and
keeps it in the cache the four share, so the others find it there. If that cannot work
(offline, behind a proxy that `HTTPS_PROXY` does not name, or a tool built from source whose
version has no release), it compiles the grammar instead, as below. With no C compiler either,
the tool says why the download failed and what to install:
`couldn't download the python grammar (no release for 0.1.0); install a C compiler: xcode-select --install`.

A grammar of your project's own is always compiled on your machine, so you need a C compiler
on PATH: `cc`, `gcc` or `clang`, whichever is found first. Without one, `scry doctor` and the
first review say so and how to get one:

| platform | install |
|---|---|
| macOS | `xcode-select --install` |
| Linux | `apt install gcc` (or your distribution's `gcc`) |
| Windows | install MinGW-w64 (gcc) |

A user name or folder with letters outside Windows-1252 (such as `日本`) is fine: the grammar is built in a plain-ASCII temporary folder and moved into your cache.

The downloaded or compiled grammar is kept in your cache: `~/.cache/sorcerer/grammars` on Linux and macOS
(`$XDG_CACHE_HOME/sorcerer/grammars` when that is set), `%LOCALAPPDATA%\sorcerer\grammars` on
Windows. With none of those variables set, scry has nowhere to keep grammars and says which
to set (`there is no place for the grammar cache: neither XDG_CACHE_HOME nor HOME is set`);
it never keeps them under the project.

## What a language file holds

| key | meaning |
|---|---|
| `files` | globs over paths in the project: which files are this language's |
| `grammar` | `{ git = "…", rev = "…" }`, or `{ path = "…" }` for a grammar on disk (relative to the language file's directory). A repository that holds two grammars names the folder of one with `dir`: `{ git = "…", rev = "…", dir = "tsx" }` builds `tsx/src` |
| `comment` | how a comment starts (`#`, `//`, `<!--`): allow comments, owned regions' markers and an answer lackey keeps are written with it. Leave it out for a language with no comments (JSON): it then has no allow comments and no regions |
| `comment_end` | how a comment ends, for a language whose comments close (`-->`, `*/`): markers are then written `<!-- spellbook:region … -->` |
| `unit_words` | how a prompt describes a unit of this language |
| `unit_separator` | joins a method to its type in a unit's name; `.` unless set (Rust ships `::`) |
| `[unit] name` | patterns that read a unit's name from its first line, when the queries do not |

Two tables are read by [conjure](conjure.md): `[test]` (which no shipped language sets: your
project does) and `[imports]`; spellbook reads `[test]` too, with the keys that run the tests
([Tests](spellbook.md#tests)), and `[holes]` (below). Other tables belong to individual tools and are
described in their chapters.

## What conjure reads from a language

Conjure needs two facts about a language, and takes both from the language file:

```toml
[test]
# Where a file's tests live. `{= dir =}` is the file's folder and `{= stem =}` its name without
# the extension. Leave it out and conjure says no test file is known for the language.
tests_for = "{= dir =}/{= stem =}_test.gleam"
# The tests live in a folder tree beside the code's: src/app/cart.gleam is tested in
# test/app/cart_test.gleam.
dir_replace = ["src/", "test/"]

[imports]
# Where an import's file may be: `{= path =}` is the import's words joined by `/`, so
# `import app/cart` is `app/cart`. The first template that names a file that exists wins; the
# import is then tried once more without its last word, which may be a name inside a module
# rather than a module. Python ships four (`{= path =}.py`, `{= path =}/__init__.py` and the same
# under `src/`).
resolve = ["src/{= path =}.gleam"]
# What separates an import's words when it is not the unit separator.
separator = "/"
# Leading words that name no folder: Rust's `use crate::a::b` is `src/a/b.rs`.
drop_first = []
```

Where tests live is each project's choice, so no shipped language has a `[test]` table. For a
shipped language, write only that table in your project's
`.sorcerer/languages/<name>/language.toml` and every other key still comes from the shipped
file; [Where your tests live](conjure.md#where-your-tests-live) has examples.

An import written as a relative path, as ECMAScript's `import { Booking } from "./models"`,
says so with `separator` and `{= dir =}`:

```toml
[imports]
# What separates an import's words when it is not the unit separator.
separator = "/"
# `{= dir =}` is the importing file's folder. A `.` or `..` in the filled path is folded away, so
# "./models" from booking/closeTable.ts is booking/models.ts; a path that climbs out of the
# project is never looked at.
resolve = ["{= dir =}/{= path =}.ts", "{= dir =}/{= path =}/index.ts"]
```

`dir_replace = [from, to]` makes `{= dir =}` the file's folder with its first `from` made `to`
(Maven's `["src/main/", "src/test/"]`); a file whose folder has no `from` then has no known test
file.

Imports are found by a query file, `queries/imports.scm`, that captures each imported path as
`@import.path` and nothing else (no `@name`, no `@definition.*`, so it adds no unit). Python's:

```scheme
(import_from_statement module_name: (dotted_name) @import.path)
```

A key that is not in the tables is an error naming the language and the table. A language with
no `imports.scm` has no related files, and conjure still works.

## What spellbook reads from a language

Spellbook writes a placeholder where a generator leaves a hole, and takes the placeholder of
each kind from the language file:

```toml
[holes]
# One template per kind, filled with the hole's {= name =} and {= instruction =}. Python ships
# these four; Rust ships ident = "todo_{= name =}", type = "()", todo!("hole …") for expr and
# block, and stmt = "todo!(\"hole …\");" for a statement among others.
ident = "todo_{= name =}"
type  = "object"
expr  = "None  # hole {= name =}: {= instruction =}"
block = "raise NotImplementedError(\"hole {= name =}: {= instruction =}\")"
```

Every placeholder must parse where its kind belongs (`ident` and `type` in a declaration,
`block` as a body, `expr` as a value, `stmt` as one statement among others: what a fix's
`replace` text writes where a statement was), because spellbook parses every file it plans before it
writes it. `expr` and `block` should carry `hole {= name =}:` in the code: that is how
`spellbook holes` finds them again, anywhere in the file. A generator that uses a kind the
language does not have is refused with the kinds it has; a value that is not text is an error
naming the language and the kind.

A project's own `[holes]` (in `.sorcerer/languages/<name>/language.toml`) replaces the shipped
table whole, as any table does, so it restates every kind its generators use.

### What anchors and fixes read

An `insert` edit's phrase (`end of parameters in CloseTable.__init__`) and a fix find their place
through the language's query captures, never by the language's name or its grammar's node names.
A language gets each target by having the captures below; one it lacks makes that target say
what is missing instead of guessing.

| capture | query file | what it marks | used by |
|---|---|---|---|
| `@import.path` | `imports.scm` | what an import names | `imports` |
| `@definition.function`, `@definition.method`, `@definition.class` (and any `@definition.<kind>` around them), with `@name` | `tags.scm` | definitions by name | `function NAME`, `class NAME`, `Class.method` |
| `@reference.call` with `@name` | `tags.scm` (Rust adds `calls.scm`) | calls; a struct literal counts as a call of its type. The call's argument list is the `@arguments` inside it that no smaller call inside it holds, wherever it sits (a grammar that nests the list one level down, or follows it with a trailing lambda, still works: Kotlin captures the whole `call_expression`; a grammar with no call node captures a run, as Dart does, see [Queries](#queries)) | `call NAME` |
| `@function.inner`, `@class.inner`, `@statement.outer` | `textobjects.scm` | a body, and a block's statements | `start of`/`end of` a function or class |
| `@parameter.inner` | `textobjects.scm` | one item of a list | `parameters in`, `call` |
| `@comment.outer` | `textobjects.scm` | a comment (left out of bodies and lists; allow comments are read from it) | all |
| `@parameters`, `@arguments` | `lists.scm` | a definition's parameter list, a call's argument list | `parameters in`, `call` |
| `@docstring` | `docstrings.scm` | a string documenting the file (Python) | `imports` in a file without any |
| `@preamble` | `preamble.scm` | the line that heads a file before its imports: a `package` or file-scoped `namespace` line | `imports` in a file without any (it goes after it) |
| `@placeholder` | `placeholders.scm` | a statement that does nothing yet (`pass`, `todo!()`) | core's facts: an empty body |

And one key, for what the code cannot show:

```toml
# The separator a list of one item, or of none, takes when an item goes in (a longer list shows
# its own, between its last two items).
[syntax]
list_separator = ","
```

The shipped `lists.scm`, `docstrings.scm`, `placeholders.scm` and Rust's `calls.scm` are
sorcerer's own and short; start from them for a new language.

### What rules read

A rule's `except_annotated` (see the spellbook chapter, "Rules and check") reads the language's
`annotations.scm`. Each match pairs an annotation with the item it marks:

| capture | what it marks |
|---|---|
| `@annotation` | an attribute, decorator or annotation (`#[cfg(test)]`, `@pytest.fixture`); its text is what the rule's regex is matched against |
| `@annotated` | the item that annotation marks: the function, module, class or field |

Write one match for each annotation of an item, so that stacked annotations all count. Rust
ships

```scheme
((attribute_item) @annotation
  .
  [(attribute_item) (line_comment) (block_comment)]*
  .
  (_) @annotated)
```

which pairs each attribute with the next sibling that is not an attribute or a comment (it
also pairs it with the ones in between, which do no harm), and
`(_ (inner_attribute_item) @annotation) @annotated`, which pairs an inner attribute
(`#![cfg(test)]`) with the file, module or block it is written in. Python ships one pattern over
`decorated_definition`: each `(decorator) @annotation` with its `definition: (_) @annotated`.
A language without `annotations.scm` has no annotations: a rule's `except_annotated` skips
nothing in its files.

### What the test runner reads

Which parts of a file are tests is a query file no shipped language carries:
`queries/tests.scm`, written by a pack or your project beside its `[test]` table, since what marks
a test (`#[test]`, `#[tokio::test]`, a `test_` prefix, `it(…)`) is the project's choice of tools.
See [Tests](spellbook.md#tests) for a whole example.

| capture | what it marks |
|---|---|
| `@test`, `@test.name` | a whole test and its name |
| `@test.group`, `@test.group.name` | what groups tests (a `describe`, a test class, a module of tests) and its name; optional |

The calls a test makes are read from the `@reference.call` captures above: a test that calls
`add_set` is a test for `Workout::add_set`. `[test] test_id`'s `{= module =}` and
`{= code_module =}` slots read `[imports] resolve` backwards, so a language whose tests are named
by import path needs `[imports]` too.

### What the domain model reads

Spellbook reads a hand-written aggregate (see [the domain model](spellbook.md#the-domain-model))
from the shape of a file's types: their names, their fields with each field's type as written,
and the methods of their own impls. A language gets this with a `shapes.scm` and a `[shape]`
table; a language without them reads nothing, and `spellbook model` says so for its files.

| capture | what it marks |
|---|---|
| `@shape.type`, `@shape.name` | a type (a struct, a class, an enum) and its name |
| `@shape.public`, `@shape.generics` | its visibility and its generic parameters, each only when written |
| `@shape.variants` | an enum's list of variants: what makes the type an enum, even with none |
| `@shape.variant`, `@shape.variant.name`, `@shape.variant.data` | one variant, its name, and the fields it holds when it holds some |
| `@field`, `@field.name`, `@field.type` | a field, its name (leave it out for a field by position: they are named `0`, `1`, …), its type |
| `@field.public` | a field's visibility, only when written (`model.toml`'s `fields = "public"` checks it) |
| `@method`, `@method.of`, `@method.name` | a method of a type's own impl (not a trait's), the type it is for, its name |
| `@method.public`, `@method.receiver`, `@method.generics`, `@method.returns` | its visibility, receiver, generic parameters and return type, each only when written |
| `@param`, `@param.name`, `@param.type` | a parameter (the receiver left out), its name (for `mut name`, capture the name alone) and type |
| `@import.path` | a path the file imports (`imports.scm`): a bare reference name shared by two features is settled by the import that ends in it |
| `@shape.nested` | a part of the file that is not its top level (a module's body, a function's body): nothing inside it is read |

A field belongs to the type around it, a parameter to the method around it, and a method to the
type its impl names. A field by position has no node of its own, so Rust captures its visibility
as the sibling just before its type (`pub u32` in `struct Pair(pub u32, String)`). Rust's file captures no trait impl and no impl that declares generics. A
receiver written with its type (`self: &mut Self`) is captured as `@method.receiver` and is then
not a parameter.

The `[shape]` table says what the type text means. Rust ships:

```toml
[shape]
# A pattern's `{}` is a type inside it; whitespace is squeezed out of a type before it is read.
optional       = "Option<{}>"            # the value may be absent
many           = "Vec<{}>"               # an ordered list of values
result         = "Result<{}, {}>"        # a method that may fail: its value, then its error
itself         = "Self"                  # the type a method belongs to
path_separator = "::"                    # a type is matched by its last segment
# a receiver that changes the value; `{}` stands for any name (a lifetime)
changes        = ["&mut self", "&'{} mut self", "self: &mut Self", "self: &'{} mut Self"]
# a receiver that takes the value and gives one back
consumes       = ["self", "mut self", "self: Self", "mut self: Self"]
public         = ["pub"]                 # what makes a type, method or field public
position       = "usize"                 # a method's parameter of this type is a place in a list
```

`position` makes a method's parameter of that type, bare, a place in a list (the role
`position`, see the domain model's [Where a method acts](spellbook.md#where-a-method-acts)); leave
it out when the language has no type kept for that, as a parameter of it would read as nothing
else. So `Option < Vec<a::Entry> >` reads as optional, many, `Entry`; `HashMap<String, Tag>` reads as
`HashMap` with generic arguments it cannot read. A key left out matches nothing. Rust's
`shapes.scm` is sorcerer's own and short; start from it for a new language.

### What lackey reads

[Lackey](lackey.md) cuts a saved change into regions from the same captures: a comment from
`@comment.outer`, a stub from the units and `@placeholder`, and prose from `prose.scm`:

| capture | what it marks |
|---|---|
| `@prose` | a paragraph (or any run of prose): a changed line inside one is cut by paragraph |
| `@heading` | a heading: the section of the paragraph under it, not a region of its own |

A language without them is cut as code; a file no language covers, or whose grammar does not
load, is cut as prose throughout.

## Changing a shipped language

The same directory changes a shipped language. A key you set replaces the shipped key
whole; a query file with the same name as a shipped one replaces it, and a new name adds
one. For example, to make `.pyi` stubs Python too:

```toml
# .sorcerer/languages/python/language.toml
files = ["**/*.py", "**/*.pyi"]
```

## Queries

Queries are tree-sitter's: units come from `@definition.*` captures with their `@name`,
widened by the `@function.outer` and `@class.outer` captures of a `textobjects.scm` when
the language has one: to the earliest-starting outer that holds the definition and ends where it
ends, and never over another unit it does not hold. A unit's span is what scry sends and
fingerprints; the line it is declared on is its definition's first line.

**A capture written on several nodes of one match is one run**, from the first of those nodes to
the last, everything between included. That is how a unit takes in a signature or a doc comment
that is a sibling of it rather than its parent (as nvim-treesitter's textobjects already mean a
repeated capture). Haskell's:

```scheme
; the signature, comments or pragmas between, then the equation of the same name
((signature name: (_) @_signature) @function.outer
  . [(comment) (pragma)]* .
  [(function name: (_) @_function) (bind name: (_) @_function)] @function.outer
  (#eq? @_signature @_function))
```

makes `closeTable :: Int -> Int` part of the unit `closeTable` defined on the next line. A `.`
anchor does not skip a comment, so a comment that may sit between the nodes is written in, as
above; without it the pattern does not match and the unit is not widened. The same holds for a
`@definition.<kind>` written twice: the unit itself is then the run (a signature and a body side
by side). Take in doc comments only, not every comment above a unit. A `@reference.call` written
twice is a call that is a run: in a grammar with no node for a call, the call is what is called
and the argument part after it. Dart's (shortened: the shipped pattern also takes `super.n()`,
whose `.n` is a bare `unconditional_assignable_selector`, and `x?.y()`, a
`conditional_assignable_selector`)

```scheme
; `repo.save(a, b)`: the chain's head, any selectors and comments, `.save`, then `(a, b)`
((_) @reference.call
  . [(selector) (unconditional_assignable_selector) (comment)]*
  . (selector (unconditional_assignable_selector (identifier) @name))
  . (comment)*
  . (selector (argument_part)) @reference.call)
```

makes `repo.save(a, b)` one call named `save`, so `call repo.save` and `call save` both find it.
Such a pattern also matches from a selector inside the chain (`.save(a, b)`); calls whose runs end
at the same node are one call, the run that starts first. The comments a chain may have between its
lines are written in: a `.` anchor does not skip them, and a comment left out would be taken as
the call's head. Every other capture written twice is
two captures.

Predicates `#eq?`, `#not-eq?`, `#match?`, `#not-match?`, `#any-of?`
and `#not-any-of?` are supported; a pattern using any other predicate or directive is an
error naming it, so remove such patterns from a copied file. `imports.scm` is compiled the same
way and read by conjure (related files) and spellbook (`end of imports`); the other captures
spellbook reads are in [What anchors and fixes read](#what-anchors-and-fixes-read).

Sorcerer's code reaches every language this way, through the captures and the language file,
and never names one, a grammar's node kinds or fields, or a tool (formatter, linter, test runner,
package manager). Sorcerer's own `scripts/no-language-names` and the `no-*-in-the-engine` rules
in its `.sorcerer/spellbook/rules.toml` check that on every change (the list of names comes from
the shipped languages themselves), so a language you add needs no code.
