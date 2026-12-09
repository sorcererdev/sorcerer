# Security policy

## Reporting a vulnerability

Please report a vulnerability privately, not in a public issue. Use GitHub's private
vulnerability reporting: on the [Security tab](https://github.com/sorcererdev/sorcerer/security)
choose **Report a vulnerability**. If that button is missing, open a
[public issue](https://github.com/sorcererdev/sorcerer/issues/new/choose) that asks for a private
contact and gives no details of the problem.

Say which tool and version (`scry --version`), what you did and what happened. Do not include
other people's code or secrets.

## What is in scope

- The tools and the VS Code extension in this repository: `scry`, `conjure`, `spellbook` and
  `lackey`, and `editors/vscode/sorcerer`.
- **The project-config trust model.** A project's own `.sorcerer/config.toml` can name a program
  to run (a provider's `runner`), a URL to send your code and key to (a provider's `url`), or a
  grammar to compile and load (a language file). The editor does not do any of these in a
  project until you trust it (`scry trust`). A way around that, or a way for a project's files to
  read a secret or a path the tools fence off (`.env`, `.sorcerer/state/`, files outside the
  project), is a vulnerability.
- The downloads the tools make (program archives and grammar libraries checked against their
  sha256).

Problems in Claude Code, Anthropic's API or Typesafe's Jev service are for those providers.
