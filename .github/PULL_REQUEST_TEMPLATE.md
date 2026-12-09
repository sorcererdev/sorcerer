<!-- What does this change, and why? -->

## Checklist

- [ ] Commits are signed off (`git commit -s`), certifying the
      [Developer Certificate of Origin](https://developercertificate.org/).
- [ ] `book/user/` and `book/internals/` are updated for any change to behaviour, commands, config
      keys or structure. When no chapter needs changing, a commit carries a `Book: <reason>`
      trailer.
- [ ] No test touches the network or calls a model; a test that names a language lives under
      `crates/*/tests/`.
