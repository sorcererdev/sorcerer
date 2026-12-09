# When something is wrong

Start with the doctor of the tool that misbehaves: `scry doctor`, `conjure doctor`,
`spellbook doctor` or `lackey doctor`. It prints one row for each thing the tool needs, and a row
that is not `ok` says what to do. Run it in the same terminal you start your editor from. Each
table below is a symptom, what it means, and the fix.

## First run

| you see | it means | do this |
|---|---|---|
| `command not found: scry` | the installer put the program in `~/.local/bin`, which is not on your PATH yet | open a new terminal or run the `source` line the installer printed; or add `~/.local/bin` to PATH |
| `no project at <folder>: no .sorcerer/ directory and no git repository above it; run git init or create .sorcerer/ in the project's top folder` | the tool looks for the project's root: this folder or the nearest one above it with a `.sorcerer/` (else a git repository), and found neither | run it inside your project, or make the folder one: `git init`, or `mkdir .sorcerer` |
| `provider FAIL no model provider: put claude on PATH or set ANTHROPIC_API_KEY` | sorcerer found no model | install Claude Code and run `claude` once to sign in, or set `ANTHROPIC_API_KEY` |
| `…exited exit status: 1 with no JSON reply: Not logged in` | `claude` is on your PATH but not signed in | run `claude` in a terminal and log in; then try again |
| `jev: no key; set JEV_API_KEY` (`scry doctor`: `jev FAIL`; `lackey doctor`: `jev warn`) | no Jev key in the environment | sign up (free) at [typesafe.ai](https://typesafe.ai) and put `export JEV_API_KEY=…` in your shell profile; open a new terminal. In an editor, quit it completely and start it again, since it reads the keys from the environment it started in |
| `jev: HTTP <status>: …` | Jev refused or failed the call; the status and its reply are quoted | check the key you set is the whole key and still valid at typesafe.ai. A busy Jev (status 429 or 529) is asked again after a pause before this is shown. A call that fails leaves its questions unanswered: sorcerer never guesses |
| `scry` prints nothing | normal when there is nothing to say, but it may also not have looked | run `scry -v` to watch the run, or `scry log` to read the last one: *Scope* says which files it considered and why it skipped any. The model can miss a mistake: change the file again and run it again |
| a language does not load in `scry doctor`'s `languages` row | its grammar could not be put in the cache | see the next table |

## Grammars

A tool downloads each language's grammar once, from this project's GitHub release, and keeps it in
a cache ([where](install.md#uninstall)). If the download fails it compiles the grammar instead.

| you see | it means | do this |
|---|---|---|
| `python load (downloaded)` | fetched prebuilt: all is well (a later run says `(cached)`) | nothing |
| `rust load (built with cc)` | the download did not work, so it compiled the grammar here | nothing, once: the result is cached |
| a language fails to load and no compiler is named | the download failed (offline, a proxy, no release for this version) and there is no C compiler on PATH | with a network, run again. Or install a compiler: `xcode-select --install` (macOS), `apt install gcc` (Linux), MinGW-w64 gcc (Windows). Or download on another machine; see [Behind a proxy, or offline](install.md#behind-a-proxy-or-offline) |
| `there is no place for the grammar cache: neither XDG_CACHE_HOME nor HOME is set` | no home directory in the environment | set `HOME` (Windows: `LOCALAPPDATA`) |

## Review runs

| you see | it means | do this |
|---|---|---|
| `scry: the day's cap stopped 2 units; they wait for the next run` | (a unit is a function, method or class) the day's spending cap (`budget_per_day`, $3.00 by default) ran out before every unit was reviewed. Units already reviewed are kept. With `--budget`, the message says "the budget or the day's cap" | run `scry` again: it takes the units it held back. With `--budget`, give a larger number; for the day, raise `budget_per_day` under `[scry]` or wait for tomorrow |
| exit code 1 | scry found something: open findings are in scope. It is not an error | `scry why ID`, then fix it or `scry dismiss ID` |
| exit code 2 | scry could not run (no Jev key, no provider, a bad `--since`), or no finding is open but a call failed or a cap held work back | read the line on stderr |
| `scry: review failed for src/a.py: …` | one review call failed; its units are looked at again next run | run again; if it repeats, read `scry log` |
| an error naming `findings.json` and version 1 | an older scry wrote the findings file; the new one will not read or change it | move `.sorcerer/state/scry/findings.json` aside and run again (you start with no remembered findings) |
| a finding is wrong | scry can be wrong | `scry dismiss ID` stops it here; `--everywhere` stops it in every unit. If it was a bad miss, [open an issue](https://github.com/sorcererdev/sorcerer/issues/new/choose) with `scry why ID` |

## In your editor

| you see | it means | do this |
|---|---|---|
| nothing appears on a save | the editor cannot find the program or the keys | run the tool's doctor in the terminal the editor starts from. VS Code: check `sorcerer.<tool>.enabled` and `sorcerer.<tool>.path`. Neovim: `:checkhealth sorcerer`. Started from a launcher or the Dock, an editor may not have your shell's PATH or keys: start it from a terminal, or give the full path |
| `scry is not reviewing: <reason>. Run "scry doctor".` | scry is on but cannot review | run `scry doctor` and read the failing row |
| the editor asks to *Trust* a project | the project's own config names a program to run or a URL to send your code and key to | `scry doctor`'s `trust` row says what in the config needs it; trust the project only if you trust its authors |
| lackey shows no hint after two seconds | lackey is off, has no Jev key, or does not read your line as a request | run `lackey doctor`; with no `JEV_API_KEY`, only empty function bodies are offered; restart the editor after setting a key |

## Still stuck

[Open an issue](https://github.com/sorcererdev/sorcerer/issues/new/choose) with the doctor's output and the
run log. The run log (`scry log --path` says where) holds your code and prompts: read it first
and cut what you would not show a stranger ([Privacy and data](what-sorcerer-is.md#privacy-and-data)).
