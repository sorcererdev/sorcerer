# Contributing

Thank you for helping. Two rules:

1. **Sign off your commits** (`git commit -s`). The sign-off certifies the
   [Developer Certificate of Origin](https://developercertificate.org/).
2. **The books are part of every change.** `book/user/` (using sorcerer) and
   `book/internals/` (how it works) are kept current in the same branch as the code.
   CI refuses a branch that changes `crates/` without touching `book/`.
   When no chapter needs changing (a pure refactor, a test-only fix), say why in a
   `Book: <reason>` trailer on one of the branch's commits.

Before the first `cargo test`, run `scripts/test-grammars`: it fetches the pinned grammars of
the shipped languages that are not vendored into `target/test-grammars/`, since no test touches
the network. Run it again when a pin in `crates/sorcerer-core/library/languages/` changes.

## Setting up

- **Rust.** `rust-toolchain.toml` asks for the `stable` channel with `rustfmt` and `clippy`, and
  the workspace uses edition 2024. No minimum version is declared; edition 2024 needs Rust 1.85 or newer.
- **For `scripts/test-grammars`:** a C compiler and network access (it fetches grammar sources).
  Nothing else in the tests touches the network or calls a model.
- **mdbook,** to build the two books (`mdbook build book/user`, `mdbook build book/internals`).
- **spellbook,** because the repository keeps its own conventions in `.sorcerer/spellbook/`.
  Adding a module means creating its file and running `spellbook sync`, never typing the `mod`
  line; CI runs `spellbook sync --check`. Install it with `cargo install sorcerer-spellbook`, or run it from the
  checkout with `cargo run -q -p sorcerer-spellbook --bin spellbook -- sync`.

## What CI runs

On Linux, macOS and Windows (the books and the repository checks run on Linux only):

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
scripts/test-grammars
cargo test --workspace --no-fail-fast
```

On Linux, also:

```sh
mdbook build book/user
mdbook build book/internals
scripts/no-language-names
scripts/mod-rs-declarations
scripts/layers
scripts/conflict-markers
scripts/platform
cargo run -q -p sorcerer-spellbook --bin spellbook -- check
cargo run -q -p sorcerer-spellbook --bin spellbook -- sync --check
cargo publish --workspace --dry-run
scripts/release-workflow --check
dist plan
scripts/book-check origin/main
```

(`dist` is cargo-dist 0.34.0. The workflow also runs each script's own `…-test` script; see
`.github/workflows/ci.yml` for the whole list.)

The VS Code extension (`editors/vscode/sorcerer`, Node 22) has its own CI job; from that folder:

```sh
npm ci
npm run lint
npm run test:unit
npm run build
npm run test:e2e
```

The end-to-end tests need the programs built first:

```sh
cargo build -p sorcerer-scry -p sorcerer-conjure -p sorcerer-spellbook
cargo build -p sorcerer-models --bin fake-claude
cargo build -p sorcerer-lackey --features fake-claude
```

## Style and layout

- [CLAUDE.md](CLAUDE.md) holds the style rules for the code (one level per body, short story
  functions, names, doc comments) and the repository's conventions. It is written for coding
  agents, and it is the guide for people too. Scry reviews changed code against these rules
  (`.sorcerer/scry.toml`).
- `corpus/` is the eval data and demo projects: the labelled cases scry and conjure are
  measured on, with recorded model replies, so the evals run with no network.
- `.sorcerer/` at the root is this repository's own sorcerer config: its scry rules and its
  spellbook conventions.
