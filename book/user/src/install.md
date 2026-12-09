# Install, upgrade and uninstall

The install lines are in the [README](https://github.com/sorcererdev/sorcerer#install). This
chapter has what the README leaves out: what you need first, which machines are covered, and how
to upgrade, remove and install without a network.

## What you need first

- **git.** Every tool finds your project and your changes through it.
- **A model account:** Claude Code signed in (`claude` works in your terminal), or
  `ANTHROPIC_API_KEY` set. Lackey runs Claude Code itself, so it needs `claude` signed in; an API
  key alone is not enough for it. On a Claude Code login the work is Claude Code usage and counts against
  your plan's limits; with an API key, Anthropic bills you.
- **A Jev key** (`JEV_API_KEY`), free from [typesafe.ai](https://typesafe.ai). Jev is a hosted
  service that answers sorcerer's yes-or-no questions (is this finding a nitpick, are these two
  findings the same, is this text a request to the agent). What it is sent is in
  [Privacy and data](what-sorcerer-is.md#privacy-and-data).
  - **scry** does not run without it (`scry doctor` fails the `jev` row and scry exits 2).
  - **lackey** runs without it but offers only empty function bodies: nothing you write is
    classified.
  - **conjure** asks Jev only whether code its writer dropped on a retry was dropped on purpose
    (see [Conjure](conjure.md#what-a-retry-dropped)); without a key it still conjures, and says
    the drop was not checked.
  - **spellbook** calls no model and needs no key.
- **A machine we build for:** macOS (Apple silicon or Intel), Linux (x86-64 or arm64, glibc), or
  Windows (x86-64). The release has no Linux build for musl (Alpine) and none for Windows on Arm.
  Elsewhere, `cargo install` builds from source (see the README).
- **For the editors:** VS Code 1.91 or newer; Neovim 0.10 or newer.

The installers need neither Rust nor a C compiler. A shell that can run the README's quick start
(`sh`, `sed`, a heredoc) is needed for it: on Windows use Git Bash or WSL for that block. Git
also needs a `user.name` and `user.email` before the quick start's first `git commit`.

## Upgrade

Run the same install line again: it installs the latest release over the old one. With Rust,
`cargo install --force sorcerer-scry sorcerer-conjure sorcerer-spellbook sorcerer-lackey` (leave
out the tools you do not use). The tools have no update command of their own.

In VS Code, the extension updates as extensions do. The programs it downloaded itself are kept
per version, so a new extension version fetches its own.

## Uninstall

1. **The programs.** Delete `scry`, `conjure`, `spellbook` and `lackey` from the folder the
   installer used (`~/.local/bin` by default). If you used Rust, `cargo uninstall sorcerer-scry`
   and so on. The shell installer also put `~/.local/bin` on your PATH: for each tool it added
   the line `. "$HOME/.config/sorcerer-<tool>/env.sh"` to `~/.profile`, `~/.bashrc` and
   `~/.zshrc`, and wrote `~/.config/sorcerer-<tool>/` and
   `~/.config/fish/conf.d/sorcerer-<tool>.env.fish`. Remove those lines and files. The
   PowerShell installer adds `~/.local/bin` to your user PATH on Windows: remove it there if
   nothing else lives in that folder.
2. **The grammar cache.** Grammars are downloaded once and kept for every project:
   - Linux and macOS: `~/.cache/sorcerer/grammars` (or `$XDG_CACHE_HOME/sorcerer/grammars` when
     that is set);
   - Windows: `%LOCALAPPDATA%\sorcerer\grammars`.
3. **The trust list,** if you ever ran `scry trust`: `~/.config/sorcerer/trusted.toml`
   (`$XDG_CONFIG_HOME/sorcerer/` when set; `%APPDATA%\sorcerer\` on Windows).
4. **In each project,** `.sorcerer/state/` (what the tools remember; it is not committed).
   The rest of `.sorcerer/` is your own config and notes: keep it or delete it.
5. **The editor.** In VS Code, uninstall *Sorcerer Tools* (`sorcererdev.sorcerer-tools`);
   programs it downloaded sit in the extension's own storage folder (`bin/<version>`). In Neovim,
   remove the `sorcererdev/sorcerer.nvim` plugin.

## Behind a proxy, or offline

Three things use the network (the full list is in [Privacy and data](what-sorcerer-is.md#privacy-and-data)).
Only the first two matter at install time.

**The programs.** Download the archive for your machine from the
[release page](https://github.com/sorcererdev/sorcerer/releases) on another machine:
`sorcerer-<tool>-<target>.tar.gz` (`.zip` on Windows), with a `.sha256` file beside it, where
`<target>` is one of `aarch64-apple-darwin`, `x86_64-apple-darwin`,
`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` or `x86_64-pc-windows-msvc`. Unpack it,
put the program on your `PATH`, or in VS Code set `sorcerer.<tool>.path` (for example
`sorcerer.scry.path`) to its full path in your user settings.

The VS Code extension downloads a program only when you turn its tool `on` and none is found.
It asks first, then fetches `v<extension version>/sorcerer-<tool>-<target>` from GitHub releases and checks its
sha256. For a mirror, set `SCRY_RELEASES_URL`, `CONJURE_RELEASES_URL`, `SPELLBOOK_RELEASES_URL`
or `LACKEY_RELEASES_URL` in the environment VS Code starts in, to a folder laid out like
GitHub's `releases/download`. These variables are for the extension's download only.

Behind a proxy, the extension's download goes through VS Code's `http.proxy` setting when it is
set, else the `HTTPS_PROXY` (or `ALL_PROXY`) of the environment VS Code starts in; a host named
in `NO_PROXY` is fetched directly. (`HTTP_PROXY` is for `http://` addresses only, such as a
mirror, as in curl.) Put a user name and password in the address
(`http://user:password@proxy.example:8080`) if your proxy needs them. `http.proxyStrictSSL` set to
`false` skips the certificate check, for a proxy that re-signs traffic with a certificate your
system does not trust. With neither set, VS Code 1.96 and later still find a proxy your system
settings or a PAC file name; older versions go direct.

**The grammars.** The first time a tool meets a language it downloads that language's grammar
library (a prebuilt `.so`, `.dylib` or `.dll`) from the same release, checks its sha256 and
keeps it in the grammar cache above. If the download fails for any reason, it fetches the
grammar's source with `git` and compiles it with the first of `cc`, `gcc` or `clang` on your
`PATH`. With neither a network nor a compiler, that language fails to load; `scry doctor`
says which. The grammar download goes through the proxy in `HTTPS_PROXY` (or `ALL_PROXY`), with
`NO_PROXY` as above, in the environment the tool runs in; it does not read VS Code's
`http.proxy` setting or your system's proxy settings. In VS Code the tools inherit the
environment VS Code was started in, so set `HTTPS_PROXY` there, or copy the cache over as below. To prepare an offline machine, run `scry doctor` once in a project with the same languages, using the same sorcerer
version, on a machine that can reach GitHub and has the same operating system and processor, then copy the cache folder over.

**The models and Jev.** Claude Code is run as a program (`claude`) and reaches Anthropic by
itself; the Anthropic API is `api.anthropic.com`; Jev is `api.typesafe.ai`, with no setting to
change it. None of them works offline, and Jev is required for scry, so there is no offline path
for scry.
