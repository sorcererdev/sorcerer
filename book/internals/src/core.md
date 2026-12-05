# The core

`crates/sorcerer-core`: one module a concern, in three layers. `domain/` holds data and
rules and does no I/O; `ports/` holds the traits products talk through (`CodebaseView`,
`Ledger`, `Env`); `adapters/` implements them over the disk, git and the network, and holds
the I/O half of a domain type as an inherent `impl` (`Project::open` in
`adapters/project.rs`, `Fences::for_project` in `adapters/fences.rs`, `Languages::load` in
`adapters/grammar.rs`), so callers keep the method names. `domain/doctor.rs` holds `Finding` (`Ok`, `Warn`, `Fail`),
the row result that conjure's and lackey's `doctor` share: `warn` prints as a notice and never
changes the exit code (`is_fail`).

## Config

`domain/config.rs`. One file, `.sorcerer/config.toml`, parsed once by `Config::parse`. Core owns
three tables and reads them strictly (an unknown key is an error naming it):

- `[model]` (`ModelConfig`): the provider to use, the user's `not_evidence` globs, and one
  `[model.providers.<name>]` table per provider (`ProviderConfig`: kind, url, key variable,
  runner, aliases, prices).
- `[decide]` (`DecideConfig`): the decider's model and key variable.
- `[languages]`: `names`, languages the project uses beyond the shipped ones.

Every other table stays in `Config::tables` for the product that owns it. A product reads
its table with `config.table::<ScryConfig>("scry")`; its struct carries
`#[serde(deny_unknown_fields)]`, so a typo inside `[scry]` is an `Error::UnknownKey`. A
top-level table no tool knows (`KNOWN_TABLES`) is probably a typo too, but another tool
might own it, so it is a warning in `Config::warnings`, not an error.

The environment is a seam (`ports/env.rs`): `Env` answers variables and executables on
PATH. `SystemEnv` is the real one, `MapEnv` a fixed one for tests (`adapters/env.rs`). `Cancel` (`cancel.rs`) is
the flag every long call checks.

## Project

`domain/project.rs` holds `Project`; `adapters/project.rs` opens one. `Project::open(dir)` walks up from `dir`. The first directory holding
`.sorcerer/` is the root, and its `config.toml` is read if present. With no `.sorcerer/`
anywhere above, the git root is the project and the config is `Config::default()`: that is
the out-of-the-box case, and every product must work in it. With neither, the error says
so in one sentence.

`Project::state_dir()` creates `.sorcerer/state/` on first use and writes a `.gitignore`
of `*` into it, so nothing a tool remembers is ever committed.

## Trust

`domain/trust.rs` decides; `adapters/trust_list.rs` remembers. Three things a project's own
files can set run code or move the user's API key: a provider's `runner` (a program sorcerer
starts), a provider's `url` (where the code and the key are sent) and a grammar the
project's `.sorcerer/languages/<name>/language.toml` names (C source compiled with the C
compiler and loaded into the process). `needs_trust(project)` lists each one as a `TrustReason { key,
value }`, providers by name (runner, then url), then languages by name; a language counts
when `origins["grammar"] == "project"`, so a shipped grammar or a project file that only
changes `files` needs nothing. A git grammar needs trust with or without a pinned `rev`.

`TrustList` is the user's list of trusted project roots, `trusted.toml` in `sorcerer/` under
the user's config directory (`TrustList::user`, through the platform adapter's
`user_config_dir`: `$XDG_CONFIG_HOME`, else `~/.config`, on Unix; `%APPDATA%` on Windows;
`None` when the environment names none; `TrustList::at(dir)` for tests). It reads `projects = [ … ]`, sorted. Every
question reads the file afresh; `trust` and `revoke` write it whole beside itself and rename
it over. A missing file is an empty list; a broken one trusts nothing and refuses to be
written. The key is the root `Project::open` picks, which is canonical, so a symlink and its
target are one project. `Project::root_above(dir)` gives that root without reading any
config, for a server deciding whether a file belongs to its project.

Only a server that starts by itself (an editor's) consults the list. The command line never
asks: typing a command in a project is the consent.

## Languages

`domain/language.rs`. A language is layers of TOML merged in order, then query files:

1. **shipped**: `crates/sorcerer-core/library/languages/<name>/{language.toml, queries/*.scm}`, embedded in the
   binary with `include_dir!` (`SHIPPED`);
2. **project**: `.sorcerer/languages/<name>/`, either file optional.

`Languages::assemble(root, named_in_config)` reads every layer and `merge` combines them (`LaidTogether`, then `CoreKeys` reads each core key): a top-level
key in a later layer replaces the earlier one whole, and query files merge by name.
`Language::origins` records which layer set each key (`files`, `grammar`, …) and each query
file (`queries/tags.scm`), for `doctor`. A project-only language (no shipped layer) must
have `files` and `grammar`.

Core reads `files`, `grammar`, `comment`, `comment_end`, `unit_words`, `unit_separator` and
`[unit] name` (the `CORE_KEYS`). `grammar_of` reads `{ git, rev }` with an optional `dir` (the
folder of a repository holding two grammars; `is_plain_folder` refuses an absolute one or one
with `..`) into `GrammarSource::Git { url, rev, dir }`, or `{ path }` into `Local`.
`Language::comment_marks()` gives a `CommentMarks { start, end }` (`end` for a closed comment
such as `<!-- … -->`; `None` for a language with no `comment`), with `around(text)`,
`inside(line)` (the text of a line that is one whole comment) and `without_end(text)`: spellbook's
allow comments and region markers and lackey's kept answers write and read comments through it. Every other table stays in `Language::rest` for the product that owns it;
the product reads it with the same strictness as its config table.
Most shipped code languages carry conjure's `[imports]` table there and an
`imports.scm` beside `tags.scm` (the table in the user book's Languages chapter says which); core
compiles the query like any other, and it adds no unit because it captures only `@import.path`.
None carries `[test]` or a `queries/tests.scm`, since where tests live and what marks one are the
project's choice (`tests/language.rs` `no_shipped_language_names_a_test_file` and
`tests/project_tests.rs` `no_shipped_language_has_a_tests_query` keep it so): a project or a
pack sets them in its own layer, a `.sorcerer/languages/<name>/language.toml` holding only
`[test]` and a `queries/tests.scm` beside it. `Language::table::<T>(name)` reads one of the
tables in `rest` strictly (an unknown key names the language and the table); core's own
`[test]` (`domain/project_tests/test_table.rs`) and `[imports]` (`domain/imports_table.rs`) are
read with it, and conjure reads both from core.

`Languages::for_path(rel)` gives the first language, in name order, whose `files` globs
match a project-relative path. `Language::has_unit_captures()` reads the query texts (comment
lines left out) for a unit capture (`is_unit_capture`: `@definition.<unit kind>` or `@unit.*`
but `@unit.name`) without loading the grammar, and `Languages::with_units_for_path(rel)` is
`for_path` kept only when the language has units. `FilesView` (`units`, `units_at`,
`unit_or_broken_region_at`, `facts`), conjure's editor view, scry's scope (`no units`) and both
language servers' project files go through it, so a README or a config file is never reviewed
and its grammar never loaded by scry or conjure.

## Grammars

`adapters/grammar.rs`. No grammar is compiled into a binary.
`grammar::load(cache, name, source, origin)` returns a `tree_sitter::Language` and a
`GrammarObtained` (`domain/language.rs`) that says how its library got into the cache:
`Cached`, `Downloaded`, or `Built { compiler }` (the compiler's name, such as `cc`).
`Languages::load` passes the language's `grammar_origin()`: `GrammarOrigin::Shipped` when the
`grammar` key still comes from the shipped layer, `Project` when the project's layer or
`override_grammar` set it. `Loaded.obtained` keeps the answer for doctor.

1. `library_path` names the compiled library `<cache>/<name>-<key>.<ext>`, the extension
   from the platform adapter's `shared_library_extension()` (`dylib`, `so`, `dll`). The key is
   FNV-1a 64 (`domain/fnv.rs`) over the source's identity (the git rev, or a local directory's
   path with `parser.c`'s and `scanner.c`'s sizes and times), the tree-sitter runtime's
   ABI, the OS and the arch. A changed key is a new file. A file already there is `Cached`.
2. **Downloaded** (`Grammar::put_in_cache`, `release_to_download_from`, `download_prebuilt`).
   `load` calls `load_with_compiler` with `c_compiler(&SystemEnv)`; a `Grammar` struct carries
   the cache, the name, the source and that compiler through the steps. A `Shipped` grammar
   with a `{ git, rev }` source asks the cache's release for the file of that exact name: the
   name already says the platform. `GrammarCache::user` sets `releases` to `RELEASES`,
   `https://github.com/sorcererdev/sorcerer/releases/download/v<CARGO_PKG_VERSION>`;
   `GrammarCache::at` sets none, so tests never download unless they call `with_releases`
   with a local `mockito` server. `download_prebuilt` makes two GETs on one `reqwest` blocking
   client (`release_client`: 10 s to connect, 60 s in all, at most 10 redirects, and a
   redirect policy that asks `follows_redirect(from, to)`: a hop from https to anything but
   https is refused, so a redirect cannot drop to http; the function is pure and unit-tested,
   because the mockito tests run on plain http): `<releases>/<file>`, refused past 20 MB
   (`LIBRARY_CAP`, read through `take`, so a lying `Content-Length` cannot grow it), and
   `<file>.sha256`, refused past 4 KB. `sum_matches` compares the library's SHA-256
   (`sha256_hex`) with the first word of the sum file. Only then does `put_in_place` write the
   bytes beside the library (`aside`) and rename them in. A process killed
   between the two leaves a `*.tmp-*` file; `load_with_compiler` calls
   `sweep_once_per_process`, which the first time a process uses a cache runs
   `remove_stale_temporary_files` over its directory: files with `.tmp-` in the name and older
   than a day (`STALE_AFTER`; a younger one may be another process's download) are removed,
   errors ignored. Every failure (no release, a 404,
   offline, a cut-off or oversized body, an HTML page, a bad sum) is a `DownloadFailed` with a
   few words of why (`request_failed_text`: `no release for 0.1.0` for a 404, `the download
   timed out`, `its SHA-256 did not match the release's`), and `put_in_cache` falls through
   to step 3 with it. A project's own grammar, an override and a local
   directory never download. `put_in_cache_and_open` then opens the library; a `Downloaded`
   one that will not open (built for a newer system, or wrong in the release) is deleted and
   built here instead (`build_here`).
3. **Built** (`build_here`, `build_if_absent`). A library another process put in place
   meanwhile is `Cached`. With no compiler after a failed download it stops before fetching
   anything, with `Error::NoGrammar`: `couldn't download the python grammar (no release for
   0.1.0); install a C compiler: xcode-select --install`. Otherwise it fetches a git source into
   `<cache>/src/<name>-<rev7>/` (`fetch`: `check_fetchable` allows only `https`, `ssh`, `git`
   and `file` URLs, since git's `ext::` transport would run a command, then
   `fetch_commit_into` runs `git fetch --depth 1` of the pinned rev) and compiles `parser.c`
   and `scanner.c` of `GrammarSources { root, src }` (`src` is the checkout's `src`, or
   `<dir>/src` when the language names a `dir`; `root` is the checkout) with the compiler it is
   given (`compile_where_the_compiler_can_read_paths`, then `compile_library`: when the sources' or the output's path is not ASCII, as for a Windows user named outside Windows-1252 whose MinGW `ld` would get `?` for each letter, `compile_in_scratch` copies the whole `root` (but `.git`) to a folder from `ascii_scratch_parent` in `platform/paths.rs`, so a scanner's `#include "../../common/scanner.h"` still resolves, compiles there and copies the library into place). A `dir` is part of the source's identity (`sources_identity`), so two grammars of one repository at one rev get two libraries. `build_here` asks the
   platform adapter for it: `c_compiler(env)` is the first of `cc`, `gcc` and `clang` on
   PATH, with `-shared -fPIC -O2` on Unix and `-shared -O2` on Windows.
4. `open_library` loads it with `libloading`, calls `tree_sitter_<name>`
   (`load_language_symbol`), checks the ABI
   against the runtime's range, and leaks the library handle so the language outlives
   every parser.

Three kinds of file reach `libloading`: one this machine compiled; one whose SHA-256 matched
the `.sha256` beside it on the release; and one already in the user's cache under its name,
which is trusted by name and not checked again (whatever can write the user's cache can put a
library there). The sum comes from the same server as the library, so it guards against a
broken or cut-off download, not against the release itself; trust in the release is trust in
GitHub's https. On Windows a downloaded DLL that opens but fails the ABI check stays mapped and
cannot be deleted, so its `GrammarAbi` error stands; the ABI is in the file's name, so only a
mis-built release can cause that.

The cache is the user's (`GrammarCache::user`: `sorcerer/grammars` under the adapter's
`user_cache_dir`, `~/.cache/sorcerer/grammars` on Linux and macOS,
`%LOCALAPPDATA%\sorcerer\grammars` on Windows), shared by
every project. When the environment names no user cache directory, `GrammarCache::dir` is
`Error::NoCacheDir`, `there is no place for the grammar cache: {NO_CACHE_DIR}` (`neither
XDG_CACHE_HOME nor HOME is set`; on Windows `LOCALAPPDATA is not set`), and every load fails
with it. There is no fallback under the current directory: `scry lsp` runs in the project, so
a repository could carry a library there. Every write goes to a temporary name and is renamed into place, so a
reader never sees half a library and two processes building at once race harmlessly.
`load` remembers each library once per process, failures included, except a failed fetch
or file error: being offline at first start must not cost units until a restart. A second
`load` of a library this process already opened says `Cached`. The memo's lock is held while
a library is put in the cache, so a first download (at most two requests of 60 s each) or a
compile holds up every other grammar load in the process until it is done.

A missing compiler (`build_if_absent` given `None`, and no library in the cache yet) is
`Error::NoCompiler`, `no C compiler (cc, gcc or clang) found; install one: {hint}`, with the
platform adapter's `compiler_hint()`: `xcode-select --install` on macOS, `apt install gcc`
on Linux, `install MinGW-w64 (gcc)` on Windows. Never a silent fallback:
every reader of units would be wrong in a different way. With a release for this version
and a network, a shipped language never gets that far.

The release's files come from `examples/build-grammars.rs`
(`cargo run -p sorcerer-core --example build-grammars -- <out dir>`): for each shipped
language it calls `build_if_absent` with `GrammarCache::at(<out dir>)`, so each file has the
name `library_path` will ask for, writes `<file>.sha256` (`<hex>  <file name>`) beside it, and
removes the fetched sources. The release job runs it on each platform's runner
([Releasing](releasing.md)).

Tests never fetch. `tests/grammars/{python,rust}` hold the vendored sources at the shipped pins
(left out of the published crate, `exclude` in `Cargo.toml`, and out of sorcerer's own
`spellbook check`, `[spellbook] exclude` in `.sorcerer/config.toml`: once C ships, their
`parser.c` files are C, and the check would load the C grammar and parse megabytes of generated
code looking for allow comments); every other shipped grammar is
fetched once by `scripts/test-grammars` (`examples/test-grammars.rs`, which calls
`fetch_checkout`, the build's own `fetch` with its checks) into `target/test-grammars/src/<name>-<rev7>/`;
CI runs it before the tests, cached by a hash of the language files.
`tests/support/test_grammars.rs` is the one place tests find them: `point_at_test_grammars`
overrides each shipped language's grammar (`override_grammar`) with `test_grammar_sources`, the
vendored folder or the fetched checkout (its `dir` inside); the other crates include the same
file with `#[path]`. The download tests in `tests/grammar.rs` serve a library built from the
vendored sources, and a local repository stands in for GitHub when they fall back to fetching
(`two_grammar_repo` holds two grammars, one including a header above its own folder).

`build.rs` tells cargo to scan `library/languages/`, since `include_dir!` notices a changed
file but not a new one.

## The language corpora

`corpus/languages/<name>/` (its README has the layout) is one tiny project per shipped language,
and four harnesses run every one of them, reading only data, each test listing every language
that fails: `tests/languages.rs` here (the grammar on disk, every query compiling, every base file
parsing, the units against `expected/units.txt`), and the `tests/languages.rs` of spellbook
(the corpus case runners of `tests/support/corpus_cases.rs`), lackey (cut regions) and conjure
(related files and test path). `tests/support/language_corpora.rs` holds what they share
(`shipped_language_names`, `base_files`, `matches_golden`, which writes the golden under
`LANGUAGES_BLESS=1`). Adding a shipped language adds its corpus, and no harness code.

## Units

`domain/unit.rs` and `domain/query.rs`. `Languages::load(name, cache)` gives a `Loaded`: the language,
its grammar, and its query files compiled by `query::compile`, which refuses any predicate
or directive the `tree-sitter` crate would silently ignore (only `#eq?`, `#match?`,
`#any-of?` and their `#not-` forms are evaluated).

`units_of(loaded, text)` parses the text (`Loaded::parse`, which `facts_of` uses too), runs
every query file over it once (`Captures::of`, below), reads the definitions with
`definitions_of(captures, text)`, and turns them into units with `named_units`. `definitions_of`
is the one reader of rules 1, 2 and 5: anything else that needs a definition's nodes (facts'
`body_is_empty`, spellbook's anchors) calls it rather than reading matches by hand. Each
`CapturedDefinition` holds the capture, the bare name, the definition's own nodes (a
`NodeRun`), its `WholeDefinition` and its body nodes. In it, `found_definitions` (each match's
`definition_in`), `reduced_where_they_partly_overlap` and `one_per_run` read rule 1, and
`WholeDefinition::of` rule 2. The rules:

1. **A definition** is a capture named `definition.<kind>`, for a kind in `UNIT_KINDS`
   (function, method, class, interface, module, type, impl, instance), or `unit.<anything>`
   other than `unit.name`, in a match that also captures `@name`. Its bare name is the
   `@name` texts in source order. **A capture written on several nodes of one match is one
   run** (`domain/node_run.rs`, `NodeRun`): from where the first starts to where the last
   ends, everything between included, the nodes in file order and never none; nothing asks
   them to share a parent. That is how a unit that is two sibling nodes (a signature and its
   body) is one definition. A run captured by two patterns is one definition. A run that
   partly overlaps another definition (only a mistaken query does that: two nodes of one tree
   never partly overlap) is cut down to its last node.
2. **Its whole** (`WholeDefinition`, the unit's `span`) is the definition widened to the
   earliest-starting `@function.outer` or `@class.outer` run (`Captures::runs`) that holds it,
   ends where it ends, and is nested in or apart from every other definition: it may hold
   another definition only when the definition itself holds it, may sit inside one only when
   that one is wider still, else must share no byte and no line with it (a doc comment written at
   the end of the previous unit's last line would otherwise make the two spans cross, since every
   reader of a span reads lines). That is how a Python decorator joins its
   function, and how Haskell's signature and haddock, or Elm's doc comment and annotation, join
   theirs (several `@function.outer` in one match: one run). The guard keeps a sibling run from
   reaching over the previous unit, and an outer as wide as the class around a method (a class
   that ends where its last method ends) from becoming the method's whole; the property test in
   `tests/languages.rs` (`every_units_spans_nest_and_hold_their_definition_and_body`) holds every
   corpus to it. The unit also keeps **its definition's own lines** (`Unit.definition`): the line
   a unit is declared on is `definition.start`, never a doc comment's line. The fingerprint is
   over the whole `span`, so a changed signature or doc changes the unit.
3. **Its name** is qualified one level by containment: the bare name of the innermost
   other unit around it, then the language's `unit_separator` (`Order.cancel`,
   `Order::new`).
4. **Its kind** comes from the capture's suffix. A `function` inside a class, impl or type
   is a `Method`.
5. **Its body** is what `textobjects.scm` captures as `@function.inner` or `@class.inner`
   inside it and no smaller definition holds (`Captures::body_of`): Python's block, Rust's
   items between the braces. A definition with nothing in its body (`fn f() {}`) has none.
   A trap for a language whose definition node is bigger than its function node: R's tags
   capture the whole assignment `f <- function(…) …`, so its `textobjects.scm` makes that
   assignment the `@function.outer` (the upstream query took the `function_definition` inside
   it), and an outer strictly inside the definition would count as a smaller definition and hide
   the body (`library/languages/r/queries/textobjects.scm`; Elixir's `def` call is both). An
   outer that is one of the definition's own nodes is not a smaller definition (`is_own` in
   `captures.rs`): when a unit is a signature and a body side by side, the body may be an outer
   too, and what is in it stays the unit's own.

A Rust impl is a unit named by its type (`queries/impls.scm`), so methods of a trait impl
are still `Type::method`. `unit_at(units, line)` gives the innermost unit holding a line. When the parser has lost a unit, `unit_or_broken_region_at`
(`domain/broken_region.rs`) falls back to the innermost ERROR node holding the line, as a `Unit`
of kind `BrokenRegion`; scry does not use it, conjure does (through `CodebaseView`).
Units are nested: a changed method also changes its class.

## Captures: the only way core looks at a tree

`domain/captures.rs`. The engine never names a grammar's node kinds or fields, and never a
language (`scripts/no-language-names` and the `no-*-in-the-engine` rules of
`.sorcerer/spellbook/rules.toml` refuse it; the script reads the code languages, those whose
queries capture units, and their `files` extensions from `library/languages/`, and fails when
the rules' lists drift from it). One-letter names and extensions (`c`, `r`, `.h`, `.R`) are
skipped by both: checking them would refuse every one-letter test dummy (`"c"`, a rule id
`"r"`) and tree-sitter's own `"parser.c"`/`"scanner.c"`, which `adapters/grammar.rs` must name.
That is an accepted risk: an engine branch on `"c"` or `"r"` is not caught, and review is the
only guard. Everything it needs from a tree is a capture the
language's queries write. `Captures::of(loaded, tree, text)` runs every query file once and keeps
each match; `nodes(names)` and `is(name, node)` read them, `runs(names)` (one `NodeRun` per match and name: the nodes a name marks in one match,
first to last), `calls(text)` (each `@reference.call` as a `Call`: its `NodeRun` and its `@name`;
calls whose runs end at the same node are one, the run that starts first, which is how Dart's
patterns that match `a.b(2)` and `.b(2)` give one call) and four helpers answer the
questions products ask. A definition is a `&NodeRun` (`NodeRun::from(node)` makes one of a single
node):

| helper | answers | from |
|---|---|---|
| `body_of(definition)` | the definition's own body | `@function.inner`/`@class.inner` inside it that no smaller `@function.outer`/`@class.outer` holds (one of the definition's own nodes is not smaller) |
| `body_items(definition)` | the body's items, comments out | the same, a block whose children are `@statement.outer` opened into them, `@comment.outer` dropped |
| `own(name, definition)` | a capture that belongs to the definition (its `@parameters`) | the same ownership rule |
| `arguments_of(call)` | the `@arguments` list the call owns, anywhere inside its run | the lists inside the call that no smaller `@reference.call` run inside it holds (a shorter run ending at the call's last node is the same call); of several, the one no other holds, then the first (`f(g(x))`: `(g(x))` is `f`'s; Kotlin's `k(1) { g(3) }`: `(1)` is `k`'s) |
| `list_items(list)` | a bracketed list's items | `@parameter.inner` whose parent is the list |

`named_by(capture, name_capture, text)` gives each node captured under a name with the text of its match's name capture: the tests'
`@test`/`@test.name` and `@test.group`/`@test.group.name` (`TEST`, `TEST_NAME`, `TEST_GROUP`,
`TEST_GROUP_NAME`) are read with it.

The table of capture names, and which query file writes each, is the module's doc comment;
`book/user` lists them for a person adding a language. A language without a capture gets
nothing from the feature that reads it (no comments, no anchors), never a guess.

## A project's tests

`domain/project_tests/` decides everything about a project's tests, one file a step;
`ports/test_runner.rs` is where a run happens, `adapters/process_test_runner.rs` the process
behind it, and `adapters/project_tests.rs` (`ProjectTests`) reads the files and drives a run.
Spellbook's command line and server use them; lackey, conjure and scry can later without
spellbook installed.

- `test_table.rs`: `TestTable` (`tests_for`, `dir_replace`, `test_id`, `file_id`, `run_tests`,
  `run_file`, `run_all`, `format` as `OutputFormat::{Lines, JunitXml}`, `report`, `root`,
  `timeout`, `lines` as `LinePatterns`), every key strict, none filled in from another.
- `paired_file.rs`: `tests_path` (forwards: `{= dir =}` with `dir_replace`'s first `from` made
  `to`, and `{= stem =}`) and `code_path_of` (backwards: the template made a regular expression,
  `template_as_pattern`, its text exact, `{= dir =}` any folder, `{= stem =}` one name; a filter
  or another value cannot be read back; the code file takes the test file's extension and must
  give the test file back forwards). `imports_table.rs`'s `ImportsTable::import_name_of` reads
  `[imports] resolve` backwards the same way, for the `{= module =}` and `{= code_module =}`
  slots: of the templates made of text and one plain `{= path =}`, the one that leaves the
  shortest path wins (`src/a/mod.rs` is `a`, not `a::mod`).
- `test_cases.rs`: `test_cases_of(loaded, text)` gives each `@test` (the run of the nodes one match
  writes it on, `test_runs`; two matches ending together are one test, the widest) as a `TestCase { name,
  groups, span, calls }`: its `@test.name`, the `@test.group.name`s of the groups around it
  (outermost first), its lines, and the names its `@reference.call`s call (R8's calls), each
  once. `has_tests_query(language)` is whether `queries/tests.scm` exists.
- `tests_for_place.rs`: a `PairRead` (the asked file, its `Role`: `Code { tests }`,
  `Tests { code }` or `Both` when `tests_for` names the file itself; whether each file exists;
  the test file's cases, `None` without `tests.scm`; the code file's units) and
  `tests_for_place(pair, Asked::Line | Asked::File)`: the six rules of its doc comment, giving
  `TestsChosen { tests_file, code_file, chosen: Chosen::Cases | WholeFile, why: WhyChosen }`
  or `NoTests::NotYet`. A unit is matched by its own name (the last part after
  `unit_separator`) among each test's calls. `jump_places` follows the same rules for "go to
  the tests"/"go to the code" (`Jump::Places` or `Jump::Missing`). `why_chosen_text` is the
  results' header.
- `test_command.rs`: `test_command(CommandTables, RunScope::Chosen | All, cases_of_file)` fills
  `test_id` per test (`ExpectedTest { id, file, case }`) and `file_id`, and the scope's command
  (`run_tests` with an argument that is exactly `{= ids =}` made one per id; `run_file`;
  `run_all`; `RunScope::Again` runs ids through `run_tests`). A missing key is
  `CommandStop::MissingKey`, an id that starts with `-` `CommandStop::OptionLikeId`, named by
  `command_stop_text`. `CommandTables::run_dir` makes the module slots name a file from the folder
  the runner runs in (a workspace's crate).
- `output_lines.rs`: `OutputLines` (fed one line at a time, colour codes stripped by
  `without_colours`) says what a line means (`Heard::Passed | Failed | Skipped | Broken |
  FailureLine | Other`); a failure's lines run from `opens` to the next `opens` or `closes`.
  `junit_report.rs`: `reported_cases(xml)` (roxmltree), each `<testcase name>` with its
  outcome and its failure and output lines.
- `test_run.rs`: `RunTally` (given the line reader and `FailurePatterns { location, not_message }`)
  keeps the output and each result as lines arrive (a result first heard in a failure's lines is
  `Failed`), and `ended(…)`
  gives the results (each placed by its failure's `location`, else by the expected test whose id
  is the reported name; labelled by the test's own name; its `message` the first paragraph
  after the location line) and `RunEnded` (`Passed`, `Failed`, `Broken { why }`, `NoTestsRan`,
  `Stopped`, `TimedOut { seconds }`): failed when a test failed, else broken on a `broken` line
  or a non-zero exit (the first line of error output says why). `TestRun` is a whole run, with its
  `RunRequest` (`Here`, `File`, `All`, `Ids`): what was asked. `LastRun` (`Versioned`, version 2)
  is `.sorcerer/state/tests/last.json`. Its `command` and `dir` are a record only: the state
  file is the project's (a repository can carry one), so `plan_last` asks the `RunRequest` again of
  the current, trusted table and `plan_failed` runs the failed names through `plan_ids`; a file it
  names must be a plain path inside the project (`inside_project`). The same check holds every pair
file `role_of` gives (a `..` in `tests_for` or `dir_replace` is refused) and `[test] report`
(`plain_report`); `run_dir` compares canonical paths, so neither a `..` nor a link takes the run's folder
outside; at the moment of use, `report_path` (for `remove_old_report` and `report_of`) requires
the report's folder, links followed, inside the project and the report itself not a link, else
the run ends broken before it starts; `on_disk_inside` holds each pair file on disk to the same; a filled `{= file_id =}` that starts with `-` is `OptionLikeId` too.
- `results_view.rs`: `results_view(run, KeysLine, project_file)` and `running_view`/
  `output_line` draw `ViewLine { text, spans: [RoleSpan { start, end, role }], target, fold }`,
  spans in UTF-16 code units, roles a fixed set (`passed failed broken skipped name message
  location output dim key`). Failures come first with their message and their own lines folded,
  then the others, then the whole output folded; a broken run shows the whole output unfolded.
  Any `path:line` naming a project file is a target. Nothing is cut.

`StopFlag` (the port) is raised by whoever stops a run; `ProcessTestRunner::run` starts the
command in its own process group with no terminal, reads both pipes on threads and hands each
line over as it arrives, polls the flag and the optional timeout, then `stop_group`s and hands
over what is left. `ProjectTests::pair_of(file)` reads the pair (`role_of`), `plan(language,
scope, unsaved)` makes a `PlannedRun` (command, folder: the nearest above the test file holding
a `[test] root` marker, else the root; `Reading`: the line reader or the report, and the
`FailurePatterns`), `run(planned, runner, stop, each)` removes a JUnit report left from before
(`remove_old_report`), runs it, telling `each` a `RunEvent::Line` or `RunEvent::Result` as they
come, and keeps it unless it was stopped (`keep`: an unreadable older file is replaced;
`last_run()` reads it back). `ProcessTestRunner` refuses an empty command, and when a pipe is
still open `OUTPUT_GRACE` after the group stopped it says so in a last line
(`OUTPUT_NOT_ALL_READ`) rather than cut silently.
`tests/project_tests.rs` covers it with a fake runner and one script standing in for a runner.

## Fingerprints

`domain/fingerprint.rs`. `fingerprint(text, span)` names a unit's text with formatting removed:
seven hex digits. The span's lines are trimmed (which also
drops a `\r`), blank lines are dropped, and `reflowed` joins lines a formatter split (after
an opening bracket, before a closing one, after a trailing comma). Then FNV-1a 64, first
seven hex digits.

So re-indenting, CRLF line endings, blank lines and a formatter's line splitting keep it;
any token changes it, and so does a comment. Every verdict sorcerer records is "true when
the unit hashed to this". `Fingerprint` serialises as its seven-character string.

It does not survive everything a formatter does: `cargo fmt` joining `Router::new()` and
`.route(…)` onto one line, or splitting a struct literal over several, changes it.
`domain/token_fingerprint.rs` has a second kind for that, used only to know that generated code is
still as spellbook wrote it (verdicts and the baseline keep the first).
`TokenFingerprints::of_units(loaded, text, units)` parses the text once, reads its tokens in order
(`tokens_of`: every leaf of the tree with some text, `leaves_of`, and any text between two leaves
that is not blank, trimmed, each with the line it starts on), and for each unit hashes the tokens
starting on its lines, joined by one space, a `,` just before `)`, `]` or `}` left out
(`fingerprint_of_tokens`, FNV-1a 64 like the other). `of(unit)` looks one up by the unit's span;
when the parser gives up there are none. Spaces and line breaks between tokens never count; a
space inside a string or a comment does.

`same_tokens(language, one, other)` asks the same of two whole texts of one file: both read
with `\r\n` as `\n`, parsed, the two trees' `to_sexp()` compared (the named nodes and how they
nest, so a line moved out of an indented block, or `(1,)` against `(1)`, is a difference while a
reflow is not), then `tokens_of` each, a `,` before a closing bracket left out
(`without_trailing_commas`, which `fingerprint_of_tokens` shares), and the two lists of token
texts compared. With no language
(`None`), or a text the parser gives up on, the texts are compared line by line, so `\r\n` and
`\n` are the same. Spellbook's owned files are kept by it: `cargo fmt` reflowing a file spellbook
wrote is not a difference, so the two never trade edits.

`domain/compare.rs`: `compare_units(before, after)` pairs units by name and by which of that name
they are (the second `Order` impl with the second), and says `Same`, `Changed`, `Added` or
`Removed`. Scry's scope is the `Added` and `Changed` units of a file against `HEAD`.

## Facts

`domain/facts.rs`. `facts_of(loaded, text, unit)` (and `facts_of_units(loaded, text, units)`, which
parses and reads the definitions once for every unit of a file: lackey's stub scan asks it)
tells what the code says about a unit without a
model: the lines of parse errors inside it, the lines of comments saying `TODO` or `FIXME`,
and whether its body is empty (absent, or only comments and placeholders). All of it is
read from captures: comments are `@comment.outer`, a placeholder is what the language's
`placeholders.scm` captures as `@placeholder` (Python's `pass` and `...`, Rust's `todo!()` and
`unimplemented!()`), and the body is the unit's definition's `Captures::body_items`: the
definition (from `definitions_of`) inside the unit's span whose body has the unit's body lines.
The TODO lines are read over the whole span, so a TODO in a doc comment that joined the unit is
the unit's. No language or node kind is named. Scry v1 does not use facts; conjure does.

`parse_errors_of(loaded, text)` is the same parse-error reading over the whole file: the lines
(from 1) of every error or missing node, each once, in order, and an empty list when the parser
gives up. Conjure checks a changed file with it ("parses", or "does not parse (line N)").

## Templates and name forms

`domain/templates.rs` owns the `{= … =}` template grammar the products share.
`pieces(template)` splits a template into `Piece::Text`, `Piece::Value { name, filters }`
(`{= name|pascal =}`, filters left to right) and `Piece::Hole { name, kind, instruction }`
(`{= ? handle: block | its first case =}`), refusing with a sentence a `{=` never closed,
`{= if =}`/`{= elif =}`/`{= for =}`/`{= else =}`/`{= end =}` ("works only in a template body"), an empty name and a
hole with no `: kind`. Another template language's `{{ … }}` and `{% … %}` are `Piece::Text`, so a
generator can write an askama or Jinja page (spellbook's `refuse_braced_name` still catches
`{{ name }}` around one of a generator's own names). An error quotes the template whole when it is short (a path) and by its first
line and `…` when it is longer (`excerpt`), so a mistake in a file of template is not buried in the file.
`fill(template, values)` fills the values and applies the filters; a
hole is an error there ("a hole has no value here"), because only spellbook knows what goes in
one. Conjure fills its language files' path templates with it, and spellbook fills every
one-line template with it (paths, `at`, `unless`, `with`, derives, notes, regions, fixes).

A template *body* (a file a generator creates, an insert's `text`) has a second form that loops
and branches, in `domain/template_blocks.rs`. `parse_body(template)` reads it into a tree of
`Node`s: `Text`, `Value { path, filters }`, `Hole { name, kind, instruction, line }`,
`For { item, list, distinct, line, body }` and `If { branches, otherwise, line }`. A `For`'s
`list` is a `Path`, so a loop walks `fields`, a record's part (`root.types`) or an outer item's
part (`t.fields`); `loop_items` resolves it through the same `Lookup` as a value. `distinct` is
the part named by `{= for f in fields distinct kind =}` (`for_tag` reads the five words):
`first_of_each_value` keeps the first item for each value of that part, in order, before the
body repeats, so `loop.last` and `loop.index` count the kept items. Paths
(`domain/template_paths.rs`: `Path { root, steps, line }`, `Step::Field` for `.name`,
`Step::Key` for `[path]`) read into records, so `kinds[f.kind].rust` looks a row up by an item's
part. A `Step::Key` after a list picks the item whose `name` part is the key
(`Lookup::step_into`, `item_named`): `tables.tables[t.parent].type`. A name no item has is an
error naming the list and the names it has (`no_item_named_text`): `` `tables.tables[sets]`
(line 3): no item named sets (the items are workouts, entries) ``. Conditions (`domain/template_conditions.rs`: `Condition`, `Operand`, `parse_condition`)
are `==`, `!=`, `not`, `and`, `or` by precedence, without parentheses. While reading, a line
holding only one control tag is cut out whole (`control_only_lines`, `trimmed_texts`), newline
included, so a loop over three items writes three lines. Structure mistakes (a `for` with no
`end`, a stray `end`, `else` outside `if`) are errors naming the template line.

`expand(nodes, bindings, template)` walks the tree against `Bindings`, a map of `Datum`s
(`Text`, `Flag`, `List`, `Record`): a `for` repeats its body with the item and a `loop` record
(`first`, `last`, `index` from 1) in scope (`Lookup::inside_loop`), an `if` keeps its first
branch whose condition holds (a flag is itself; text and lists hold when not empty), values are
filtered as `fill` does. The result is `Expanded::Text` and `Expanded::Hole` in order, which
spellbook's `render` turns into text and placed holes. `walk_paths`, `loops_in` (each a `Loop`:
its item, its list's path and its `distinct` part) and `holes_in_loops` let spellbook check a
body when it loads, before anything renders. `walk_paths`
visits a loop's list path with the loops outside it, then the body with a `Scope` whose `loops`
pair each item with its list's `Path`.

The flat reader stays for one-line templates because they never need a loop, and keeping them
on `pieces`/`fill` means a control tag in a path is refused rather than quietly read.

`domain/generated_regions.rs`: `REGION_OPENS` (`spellbook:region`, the words that open a region
spellbook keeps; spellbook's `region.rs` takes its `OPENS` from it), `OWNED_OPENS`
(`spellbook:owned`, the words that open the first line of a file spellbook owns) and
`generated_regions_line(texts)`: `OWNED_FILE_LINE` when any text's first line holds
`OWNED_OPENS`, else `GENERATED_REGIONS_LINE` when any text holds a region. Conjure's situation and lackey's
first message and `write_file` answer add the line, so a writer adds a module by creating its
file rather than typing a line into the region.

`domain/name_forms.rs`: `words_of(name)` splits a name written in any case style
(`cancel_table`, `CancelTable`, `cancel-table`, `cancelTable`, `Cancel table`) into the same
lowercase words, and `apply_filter(filter, value)` writes them again as `snake`, `pascal`,
`camel`, `kebab`, `upper`, `sentence`, `words` or `title` (`FILTERS`); `quote_doubled` keeps the text and doubles each `'` (the SQL placeholder's string); `plural` makes the last
word plural by the rule in `plural_of` (no irregulars table) and writes snake form, so a case filter
can follow it.

## The codebase view

`ports/view.rs`. Products and the researcher's tools never touch the file system directly: they
ask a `CodebaseView` for a file's `text`, its `text_at(rev)`, its `units` (now, or
`units_at(rev)`), its units' `token_fingerprints` (a provided method that knows none; `FilesView`
parses the file), a unit's `facts`, a `grep`, a `glob`, whether a path `exists`, or the files `changed_since(rev)`
(a rename is listed as both paths, `--no-renames`, so the old path reads as deleted). The trait exists because a
separate sorcerer tool will serve a codebase as a graph over an API; when a product needs
it, that service is one more implementation of this trait.

Two more questions are git's: `diff(path, rev)` is the file's change against REV in the
working tree (`git diff --no-color --no-ext-diff`, empty for an unchanged or untracked
file), and `merge_base(rev)` is the commit where HEAD and REV last agree, so a product can
review a branch against where it left its base. An unknown REV is an `Error::Git` naming it.

`FilesView` (`adapters/files_view.rs`) is the one implementation today: the working tree (walked with the `ignore`
crate, so `.gitignore` holds), git subprocesses for `text_at` and `changed_since`, and
tree-sitter through `Languages::load` for units and facts. `FilesView::cache` gives its grammar
cache to a view laid over it (conjure's `EditorView` parses the editor's unsaved text with it).

To see units on a real file, run the demo from inside a project:

```text
cargo run -p sorcerer-core --example units -- src/orders.py
```

It prints each unit's lines, fingerprint, kind and name, then what changed against `HEAD`.

## Stores

`adapters/json_store.rs` (the data, `Versioned` and `Snapshot`, are `domain/versioned.rs`). A product's state is a `Store<T>`: one JSON file under
`.sorcerer/state/<product>/`, shaped `{"version": N, "data": …}`, where `T: Versioned`
names its `VERSION`.

- `read()` gives `Absent`, `Current(T)`, or `Unreadable(why)` (corrupt JSON, data that
  does not fit, or another version).
- `update(f)` takes an exclusive OS lock on `<file>.lock` (std's `File::lock`, released if
  the process dies), reads (absent is `T::default()`), applies `f`, writes to a temporary
  file, syncs it, and renames it over the store. So the editor's server and a command-line
  run can update one store at once and lose nothing.

Products open a store with `Store::in_project(project, "scry/findings.json")`, which
creates the state directory and its `.gitignore` first.

An unreadable store is never overwritten: `update` returns `Error::StoreUnreadable` and
the product pauses for the project, saying so in `doctor`. Starting over would bring back
every finding the user dismissed.

## The ledger and cost

Every paid call of every product is an `Errand` (`domain/errand.rs`) (when, product, verb, model,
provider, cost, tokens, seconds, whether it succeeded, a note) appended as one JSON line to
`.sorcerer/state/ledger.jsonl` through the `Ledger` port (`ports/ledger.rs`), whose
implementation is `JsonlLedger` (`adapters/jsonl_ledger.rs`). Each line is one write to a file opened
for appending, so two processes never interleave lines. `Ledger::read` skips a line that
does not parse and counts it.

`domain/cost.rs`. `spent_since(errands, product, since, offset)` sums a product's spend from a
local day on; every cap (a pass's, a day's) reads it. An errand with no known cost counts zero, and a call
that timed out after starting is recorded with its cap as its cost, since it was probably
paid for.

## Fences

`domain/fences.rs` matches; `adapters/fences.rs` resolves. `Fences::for_project(project)` lists what a researcher may never read or send
to a model: `.env*` anywhere, the tools' memory (`STATE_DIR`, `.sorcerer/state`, and
`STATE_DIR_FENCE`, everything in it), `.git/`, anything outside the root, and the user's
`[model] not_evidence` globs. `allows(path)` resolves the
path first (symlinks and `..`, through the nearest existing ancestor for a file not yet
written) and then matches with `allows_relative`, ignoring case; `allows_relative` refuses a
path still holding a `..` (`has_a_dot_dot`). A path that cannot be resolved for certain (a
`..` past a missing directory, a dangling symlink) is fenced.

**The rule for tools: memory goes under `.sorcerer/state/`.** The rest of `.sorcerer/` is the
project's own committed config and working files (`config.toml`, `scry.toml`, spellbook's
generators, templates, guides, `model.toml` and records, the notes) and is read like any file,
so a spellbook hole's guide reaches conjure's writer with no exception of its own. A tool that
keeps anything a model must not see (findings, costs, journals, caches) keeps it in the state
directory. The state directory is judged on the resolved path, so a link anywhere onto it (or
`.sorcerer/state` itself a link out) is fenced and `fenced_links` names it; `link_walk` skips
only `.git` and the state directory (`is_the_state_dir`). The other fences (`.env*`,
`not_evidence`) hold inside `.sorcerer/` as anywhere. Spellbook still writes nothing in
`.sorcerer/` but its aggregate records (`DiskWorkspace::may_write`, `is_in_sorcerer_dir`, `Fences::allows_writing`).
`is_in_notes` stays for the lackey, which writes its notes only in `.sorcerer/notes/`.

**The `.env` templates.** `ENV_FENCE` (`**/.env*`) is a glob set of its own (`env_files`), and `allows_relative` lets a path through it when `is_env_template` holds: the file name is one of `ENV_TEMPLATE_NAMES` (`.env.example`, `.sample`, `.template`), ignoring case. The exception is only to that fence, so a `not_evidence` glob still fences a template. `claude`'s glob-only deny rules still name `**/.env*`, since a glob cannot make the exception.

The researcher's tools check every path they read, and every citation is checked before
it is shown. `patterns()` gives the list as configured: `claude`'s deny rules (each as
`Read(./…)`) and what tells one walk's fences from another's; `described()` is what a prompt
says, the patterns joined (`**/.env*, .sorcerer/state, .sorcerer/state/**, .git/**`). The measurement below was made on one
`claude` version and must be made again on an upgrade. Measured with `claude` 2.1.331 on haiku
(under the earlier rules, which denied each entry of `.sorcerer/` by name): a Grep of
`.sorcerer` with a canary in `.sorcerer/state/` did not print it, and Read and Grep of
`.sorcerer/state` were refused; the state rules today are the same two patterns. A
`not_evidence` entry with no glob characters (`docs/plans`) fences the directory and
everything under it. `fenced_links()` lists the symbolic links in the project that lead out
of the root or onto a fenced path, for a researcher that cannot check each path itself.
