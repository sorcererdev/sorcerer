# Languages

Sorcerer ships the languages below. Each is two kinds of file under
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
| Bash | `.sh`, `.bash` | reviewed (functions) | `source ./x.sh` followed | rules, holes (`expr`, `block`, `stmt`), regions `#`, `function NAME` anchors, fixes | comments, stubs (`:`) |
| SQL | `.sql` | reviewed (`CREATE TABLE`, `VIEW`, `INDEX`, `FUNCTION`) | the file alone | rules, holes (`expr`, `stmt`), regions `--` | comments |
| HTML | `.html`, `.htm` | not reviewed | does not run | rules, holes (`block`), regions `<!-- -->` | comments |
| CSS | `.css` | not reviewed | does not run | rules, holes (`block`, `expr`), regions `/* */` | comments |
| Markdown | `.md`, `.markdown` | not reviewed | does not run | rules, holes (`block`), regions `<!-- -->` | prose, by paragraph |
| YAML | `.yml`, `.yaml` | not reviewed | does not run | rules, holes (`expr`), regions `#` | comments |
| TOML | `.toml` | not reviewed | does not run | rules, holes (`expr`), regions `#` | comments |
| JSON | `.json` | not reviewed | does not run | rules, holes (`expr`); no regions or allow comments | — |
| Ruby | `.rb`, `.rake`, `.gemspec`, `Rakefile`, `Gemfile` | reviewed (classes, modules, methods) | `require_relative` and `require` followed (beside the file, under `lib/`) | rules, holes (no `type`), regions `#`, anchors, fixes | comments, stubs (`raise NotImplementedError`) |
| PHP | `.php` | reviewed (classes, interfaces, traits, enums, functions, methods) | `require` and `include` of a path followed; `use` (a namespace) not | rules, holes, regions `//`, anchors, fixes | comments, stubs (`throw new LogicException`) |
| Lua | `.lua` | reviewed (functions, module functions, methods) | `require("a.b")` followed (`a/b.lua`, `a/b/init.lua`, under `lua/`) | rules, holes (no `type`), regions `--`, anchors, fixes | comments, stubs (`error(…)`) |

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
For example, with languages `c` (`**/*.c`, `**/*.h`) and `cpp` (`**/*.cpp`, `**/*.hpp`), a
C++ project that wants its `.h` headers read as C++ writes both:

```toml
# .sorcerer/languages/c/language.toml
files = ["**/*.c"]
```

```toml
# .sorcerer/languages/cpp/language.toml
files = ["**/*.cpp", "**/*.hpp", "**/*.h"]
```

A key you set replaces the shipped key whole, so list every pattern you want kept.

## Grammars

The first time a tool needs a language's grammar, it downloads the prebuilt library for your
platform from the release of your tool's version, checks it, and keeps it in your cache
([Adding a language](adding-a-language.md) says where and what happens offline). Only the
languages your files use are downloaded, once per version: the largest, SQL, is about 13 MB, C#
about 7 MB, and most are under 1.5 MB. `scry doctor` lists the languages of your project and how
each grammar got there.

## Each language's limits

- **TypeScript and TSX** are two languages from one grammar repository, because neither
  grammar parses the other's syntax: a `.ts` file is never read as TSX. JavaScript's grammar
  parses JSX, so `.jsx` is JavaScript. An ESM import written with its `.js` suffix
  (`./models.js` for `models.ts`) is not followed.
- **Go** imports name a module path (`github.com/acme/app/booking`), not a file, so conjure does
  not follow them; a test file your project names still comes along. A method's unit is named
  without its type (`IsFor`).
- **Java** imports are followed under `src/main/java` (Maven's layout).
- **C#** imports are not followed (`using` names a namespace, not a file). A file-scoped `namespace` does not prefix unit names. In config, the language is
  written `c-sharp` (`language = "c-sharp"` in a generator).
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
  `function M:f`, each named by its last word (`f`). A function assigned to a variable
  (`local f = function() end`) is a unit when it is the whole right-hand side. `require("a.b")`
  is looked for at `a/b.lua`, `a/b/init.lua` and the same under `lua/`.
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
