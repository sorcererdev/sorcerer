# Languages

Sorcerer ships 31 languages, listed below. Each is two kinds of file under
`crates/sorcerer-core/library/languages/<name>/` (a `language.toml` and its tree-sitter
queries); the tools read them and know no language themselves. A language you need that is not
here is [added the same way](adding-a-language.md), with no code.

Each tool does what a language's files let it do. A *code* language has units (functions,
methods, classes and the like), so it is reviewed, conjured in and has stubs; a config or markup
format has no units, so it gets the rest: comments, rules, generators and owned regions.

| language | files | scry | conjure | spellbook | lackey |
|---|---|---|---|---|---|
| Python | `.py` | reviewed | imports | rules, holes, regions `#`, anchors, fixes | comments, stubs |
| Rust | `.rs` | reviewed | `use` imports | rules, holes, regions `//`, anchors, fixes | comments, stubs |
| TypeScript | `.ts`, `.mts`, `.cts` | reviewed | relative imports | rules, holes, regions `//`, anchors, fixes | comments, stubs |
| TSX | `.tsx` | reviewed | relative imports (`.tsx` and `.ts`) | rules, holes, regions `//`, anchors, fixes | comments, stubs |
| JavaScript | `.js`, `.jsx`, `.mjs`, `.cjs` | reviewed | relative imports and `require` | rules, holes (no `type`), regions `//`, anchors, fixes | comments, stubs |
| Go | `.go` | reviewed | imports not followed | rules, holes, regions `//`, anchors, fixes | comments, stubs |
| Java | `.java` | reviewed | imports under `src/main/java` | rules, holes, regions `//`, anchors, fixes | comments, stubs |
| C# | `.cs` | reviewed | imports not followed | rules, holes, regions `//`, anchors, fixes | comments, stubs |
| C | `.c`, `.h` | reviewed | `#include "x.h"` followed | rules, holes, regions `//`, anchors, fixes | comments, stubs (`abort()`) |
| C++ | `.cpp`, `.cc`, `.cxx`, `.hpp`, `.hh`, `.hxx` | reviewed | `#include "x.hpp"` followed | rules, holes, regions `//`, anchors, fixes | comments, stubs (`throw std::logic_error(…)`) |
| Kotlin | `.kt`, `.kts` | reviewed | imports under `src/main/kotlin` | rules, holes, regions `//`, anchors, fixes | comments, stubs (`TODO(…)`) |
| Scala | `.scala`, `.sc` | reviewed | imports not followed | rules, holes, regions `//`, anchors, fixes | comments, stubs (`???`) |
| Swift | `.swift` | reviewed | imports not followed | rules, holes, regions `//`, anchors (no `parameters in`), fixes | comments, stubs (`fatalError("not implemented")`) |
| Dart | `.dart` | reviewed | relative `import 'x.dart'` followed | rules, holes, regions `//`, anchors, fixes | comments, stubs (`throw UnimplementedError()`) |
| Zig | `.zig` | reviewed | relative `@import("x.zig")` followed | rules, holes, regions `//`, anchors (no `call`), fixes | comments, stubs (`@panic("not implemented")`, `unreachable`) |
| Ruby | `.rb`, `.rake`, `.gemspec`, `Rakefile`, `Gemfile` | reviewed (classes, modules, methods) | `require_relative` and `require` followed (beside the file, under `lib/`) | rules, holes (no `type`), regions `#`, anchors, fixes | comments, stubs (`raise NotImplementedError`) |
| PHP | `.php` | reviewed (classes, interfaces, traits, enums, functions, methods) | `require` and `include` of a path followed; `use` (a namespace) not | rules, holes, regions `//`, anchors, fixes | comments, stubs (`throw new LogicException`) |
| Lua | `.lua` | reviewed (functions, module functions, methods) | `require("a.b")` followed (`a/b.lua`, `a/b/init.lua`, under `lua/`) | rules, holes (no `type`), regions `--`, anchors, fixes | comments, stubs (`error(…)`) |
| Elixir | `.ex`, `.exs` | reviewed (modules, `def`, `defp`, macros) | `alias`, `import`, `require` and `use` of a module in `lib/` followed | rules, holes (no `type`), regions `#`, anchors (no parameter or call lists), fixes | comments, stubs (`raise "not implemented"`) |
| R | `.R`, `.r` | reviewed (`f <- function(…)`, `f = function(…)`) | `source("x.R")` followed | rules, holes (no `type`), regions `#`, anchors, fixes | comments, stubs (`stop("not implemented")`) |
| Elm | `.elm` | reviewed | `import A.B` followed under `src/` | rules, holes (no `stmt`), regions `--`, name and import anchors, fixes | comments, stubs (`Debug.todo`) |
| Haskell | `.hs` | reviewed (one unit per equation) | `import A.B` followed under `src/` | rules, holes (no `stmt`), regions `--`, name and import anchors, fixes | comments, stubs (`undefined`, `error "not implemented"`) |
| OCaml | `.ml` | reviewed (top-level `let`, modules, types, classes) | the file alone | rules, holes (no `stmt`), regions `(* *)`, name anchors, fixes | comments, stubs (`failwith "not implemented"`, `assert false`) |
| Bash | `.sh`, `.bash` | reviewed (functions) | `source ./x.sh` followed | rules, holes (`expr`, `block`, `stmt`), regions `#`, `function NAME` anchors, fixes | comments, stubs (`:`) |
| SQL | `.sql` | reviewed (`CREATE TABLE`, `VIEW`, `INDEX`, `FUNCTION`) | the file alone | rules, holes (`expr`, `stmt`), regions `--` | comments |
| HTML | `.html`, `.htm` | not reviewed | does not run | rules, holes (`block`), regions `<!-- -->` | comments |
| CSS | `.css` | not reviewed | does not run | rules, holes (`block`, `expr`), regions `/* */` | comments |
| Markdown | `.md`, `.markdown` | not reviewed | does not run | rules, holes (`block`), regions `<!-- -->` | prose, by paragraph |
| YAML | `.yml`, `.yaml` | not reviewed | does not run | rules, holes (`expr`), regions `#` | comments |
| TOML | `.toml` | not reviewed | does not run | rules, holes (`expr`), regions `#` | comments |
| JSON | `.json` | not reviewed | does not run | rules, holes (`expr`); no regions or allow comments | — |

What the columns mean:

- **scry**: *reviewed* means scry reads the changed units of the file. A file of a language with
  no units is left out of a review (`skipped (no units)` in the run log): editing a README or a
  `package.json` costs nothing, and its grammar is not even downloaded.
- **conjure**: the imported files it reads beside the function you ask in
  ([What conjure reads](conjure.md#what-conjure-reads)). No language names a test file: your
  project says where its tests live ([Where your tests live](conjure.md#where-your-tests-live)),
  and conjure then reads the test file too. With neither, conjure still works, from the file
  alone. It does not run in a file with no units.
- **spellbook**: every language runs `spellbook check` rules and writes generators' files. The
  hole kinds are the `[holes]` a generator may use there (*holes* alone means all five: `ident`,
  `type`, `expr`, `block`, `stmt`). *Regions* shows the comment the markers are written in.
  *Anchors* are the places an `insert` edit or a fix can name (`end of parameters in …`,
  `start of function …`, `end of imports`); see
  [What anchors and fixes read](adding-a-language.md#what-anchors-and-fixes-read).
- **lackey**: *comments* means a comment you write is triaged (an instruction offered, a
  question answered on save); *stubs* means a function whose body does nothing yet (`pass`,
  `todo!()`, `throw new Error("not implemented")`, `panic(…)`, `:`) is offered; *prose* means a
  paragraph you write is triaged as text.

## When two languages match one file

A file belongs to the first language, in name order, whose `files` match it. To give such a
file to the other language, take it out of the first one's `files` in your project's
`.sorcerer/languages/<name>/language.toml`; adding it to the second's alone changes nothing.
For example, C (`**/*.c`, `**/*.h`) comes before C++ (`**/*.cpp`, `**/*.cc`, `**/*.cxx`,
`**/*.hpp`, `**/*.hh`, `**/*.hxx`), so a `.h` file is C. A C++ project that wants its `.h`
headers read as C++ writes both:

```toml
# .sorcerer/languages/c/language.toml
files = ["**/*.c"]
```

```toml
# .sorcerer/languages/cpp/language.toml
files = ["**/*.cpp", "**/*.cc", "**/*.cxx", "**/*.hpp", "**/*.hh", "**/*.hxx", "**/*.h"]
```

A key you set replaces the shipped key whole, so list every pattern you want kept.

## Grammars

The first time a tool needs a language's grammar, it downloads the prebuilt library for your
platform from the release of your tool's version, checks it, and keeps it in your cache
([Adding a language](adding-a-language.md) says where and what happens offline). Only the
languages your files use are downloaded, once per version: the largest, SQL, is about 13 MB, C#
about 7 MB, Kotlin about 6 MB, OCaml about 5 MB, Scala and Haskell about 4 MB, and most are under 1.5 MB. `scry doctor` lists the languages of your project and how
each grammar got there.

## Each language's limits

- **TypeScript and TSX** are two languages from one grammar repository, because neither
  grammar parses the other's syntax: a `.ts` file is never read as TSX. JavaScript's grammar
  parses JSX, so `.jsx` is JavaScript. An ESM import written with its `.js` suffix
  (`./models.js` for `models.ts`) is not followed.
- **Go** imports name a module path (`github.com/acme/app/booking`), not a file, so conjure does
  not follow them; a test file your project names still comes along. A method's unit is named
  without its type (`IsFor`).
- **Java** imports are followed under `src/main/java` (Maven's layout). A record is never a stub.
- **C#** imports are not followed (`using` names a namespace, not a file). A file-scoped `namespace` does not prefix unit names. In config, the language is
  written `c-sharp` (`language = "c-sharp"` in a generator).
- **C and C++**: `.h` is C. A C++ project that keeps its headers in `.h` files claims them in its
  own config ([When two languages match one file](#when-two-languages-match-one-file)). Only a
  quoted `#include "x.h"` is followed, from the folder of the including file; a system
  `#include <x.h>` names no file of yours. Units are functions, `struct`, `union` and `enum`
  definitions with a body, and typedefs; C++ adds classes, methods and `using` aliases, and
  `namespace` is not a unit. A C++ method is named `Class::method` whether it is written in the
  class or outside it (`void Booking::close() { … }`). A prototype is no unit, and nor is a C++
  function written `= default` or `= delete`.
- **Kotlin** is pinned to the grammar's main branch (`d6af96d`, 2026-10-31), not a release: the
  last release, 0.3.8 (2024-08), cannot parse Kotlin 2 syntax that main can. Units are classes
  (interfaces and enums too), objects, named companion objects, functions and methods; properties
  and type aliases are no unit. Imports are followed under `src/main/kotlin` (Gradle's layout). A
  function with no body, or `{}`, or only `TODO(…)`, is a stub; a `data class` is never one, and nor is a class
  declared by its constructor parameters alone (`class Table(val n: Int)`; with `{}` it is). A call is named by
  its callee as written (`call repo.save` and `call save` both match), and a trailing lambda after the
  arguments is fine.
- **Scala** units are classes, traits, objects, enums, and the `def`s in them or at the top of a
  file (Scala 3); a `package` is no unit and `val`s, `type`s and enum cases are not either.
  Imports are not followed: the grammar writes `import a.b.C` as separate words, which conjure
  cannot join into a path. A `def` with no body, or `{}`, or only `???`, is a stub; a `case class` is never one, and nor is a class
  declared by its parameters alone (`class Table(n: Int)`; with `{}` it is).
- **Swift** pins the tag `0.7.3-with-generated-files`: the 0.7.3 release itself ships no
  generated parser. An `import` names a module, not a file, so conjure follows nothing. An
  extension is a unit named by the type it extends; a protocol's requirements are not units. A
  function's parameters have no list of their own in this grammar, so there is no
  `parameters in` anchor.
- **Dart** pins a commit of the grammar's master branch: the grammar has no release. It writes a
  function's signature and its body as two pieces with nothing around both; a function or method
  unit is both, with the `///` doc comments and annotations directly above it (a plain `//`
  comment above is not taken in, nor anything above it), and `parameters in F` puts a parameter
  into the signature's list. A class, mixin, extension or enum takes in its `///` doc comments. A
  method with no body (abstract, external) is not a unit. The grammar has no node for a call
  either: a call runs from the head of its chain to its arguments, so `call repo.save` and
  `call save` both find `repo.save(a, b)` (also written over several lines, with comments
  between them), and conjure names it `repo.save`. A cascade (`a..b(1)`) is not a call, nor is
  `new Foo()` or `const Foo()` (`Foo()` is). A relative `import 'x.dart'` is
  followed when it is written in single quotes; one in double quotes, and `package:` and `dart:`
  imports, are not.
- **Zig** units are top-level functions, containers (`const X = struct {…}`, and `enum`,
  `union`, `opaque`) and the functions in them; a `test "…"` block is not a unit. Zig keeps its
  tests in the file itself: a project that wants conjure to read them sets
  `tests_for = "{= dir =}/{= stem =}.zig"`. A call's arguments have no list of their own in this
  grammar, so there is no `call` anchor. An `expr` hole is `@compileError("hole …")`: Zig has no
  block comment to carry the hole's text.
- **Ruby** methods are named by their own name (`for?`, `self.open?` is `open?`), and a class in a
  module is named `Booking.CloseTable`. A method written without parentheses or parameters has no
  parameter list, so `parameters in` cannot add one. `require "a/b"` is looked for under `lib/`
  and `require_relative "x"` beside the file; a `require` of a gem is not followed.
- **PHP** reads the grammar with its HTML (a `.php` file may hold markup around `<?php`). A
  `namespace` is not a unit and does not prefix names. `use` names a namespace, which Composer maps
  to a folder, so it is not followed; `require`, `include` and their `_once` forms are, when the
  path is a string or `__DIR__ . '/x.php'`. An interface's methods have no body, so they read as
  stubs.
- **Lua** units are functions: `function f`, `local function f`, `function M.f` and
  `function M:f`, each named by its whole name (`f`, `M.f`, `M:f`; a function in a table
  constructor, `{ f = function() end }`, is named by the field alone). A function assigned to a variable
  (`local f = function() end`) is a unit when it is the whole right-hand side. `require("a.b")`
  is looked for at `a/b.lua`, `a/b/init.lua` and the same under `lua/`.
- **Elixir** units are `defmodule`, `defprotocol` and `defimpl` (each a module) and the functions
  and macros in them (`def`, `defp`, `defmacro`, `defdelegate`, `defguard`), named with their module
  (`Booking.CloseTable.close_table`); each clause of a function with several is a unit. A module
  is followed from an `alias`, `import`, `require` or `use` when it is `lib/<module in snake
  case>.ex` (`Booking.CloseTable` is `lib/booking/close_table.ex`); a grouped `alias A.{B, C}`
  is not followed. A `def` head is a call, not a list, so there are no `parameters in` or `call`
  anchors. Holes have no `type` kind.
- **R** units are named functions: `f <- function(…)` and `f = function(…)`, not a function
  passed as an argument. `source("x.R")` is followed (as written, then beside the file); `library(x)`
  names a package and is not. Holes have no `type` kind.
- **Elm**: a function's unit takes in its doc comment (`{-| … -}`) and its type annotation, and a
  type's its doc comment; an ordinary `{- … -}` comment above stays outside, and so does the
  module's doc comment right after the `module` line. A union type's variants are not units.
  Functions are curried, so there are no parameter or argument anchors. `import A.B` is followed to
  `src/A/B.elm`.
- **Haskell**: a function written as three equations is three units of one name; the first takes in
  the type signature, any comments or pragmas between, and, at the top level, the haddock above the
  signature (a class method's haddock stays outside); the others are their own lines. A type or
  class takes in its haddock. A signature with no equation next to it is no unit. A `where` or `let`
  binding is no unit; the methods of a class or instance are (`Bookable Booking.holds`). Functions
  are curried, so there are no parameter or argument anchors. `import A.B` is followed to
  `src/A/B.hs`; where the tests live is up to your project.
- **OCaml** ships implementation files only: `.ml`. An interface (`.mli`) has no language yet.
  Units are the `let` bindings at the top of a file or of a `struct … end`, modules, module types,
  types and classes; a `let … in` inside a body is not a unit. `open M` names a library module,
  not a file, so conjure follows nothing. Functions are curried, so there are no parameter or
  argument anchors; where the tests live is up to your project.
- **Bash** units are functions (`name() { … }` and `function name { … }`): a script's top-level
  lines are no unit.
- **SQL** is DerekStride's broad dialect, not one vendor's: vendor syntax (such as Postgres
  `DO $$ … $$`) may parse with errors. Units are the `CREATE` statements; there are no stubs and
  no list anchors (`parameters in`, `call`).
- **Markdown** is the block grammar only: rules see paragraphs, headings, lists and code blocks,
  never inline links or emphasis. Lackey cuts a change in prose by paragraph, as it did before
  Markdown had a grammar. An HTML comment (`<!-- … -->`) is a comment; another HTML block is not.
- **JSON** has no comments, so it has no allow comments, no owned regions, and nothing for
  lackey to read.
- **HTML, CSS, YAML, TOML** have no units: they are reviewed by your rules, not by scry.
- **CSS** uses our fork of tree-sitter-css (`sorcererdev/tree-sitter-css`, upstream v0.25.0 plus
  pull request #105), because the released grammar cannot parse modern CSS such as `@container`
  queries and a plan that wrote such a file was refused with "would not parse". The shipped
  `language.toml` pins the fork's commit; it goes back to upstream once #105 is released (issue #6).

## When an existing project upgrades

Files that had no language before (`.html`, `.css`, `.md`, `.toml`, `.yml`, `.json`, and the new
code languages) now have one. `spellbook check` and the doctors load their grammars, which means
a download the first time (offline, a `couldn't download` row until you are back online), and
lackey cuts comments and hunks in them where it cut paragraphs before (Markdown keeps its
paragraphs). Scry and conjure do not load the grammar of a language with no units.
