//! Core's typed errors. Each variant's message is one sentence a user can act on.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {why}", file.display())]
    Config { file: PathBuf, why: String },
    #[error("unknown key `{key}` in [{table}]")]
    UnknownKey { table: String, key: String },
    #[error("no project at {}: no .sorcerer/ directory and no git repository above it; run git init or create .sorcerer/ in the project's top folder", from.display())]
    NoProject { from: PathBuf },
    #[error("language {name}: {why}")]
    Language { name: String, why: String },
    #[error("grammar {name}: {why}")]
    GrammarFetch { name: String, why: String },
    #[error("no C compiler (cc, gcc or clang) found; install one: {hint}")]
    NoCompiler { hint: String },
    #[error("there is no place for the grammar cache: {why}")]
    NoCacheDir { why: String },
    /// A shipped grammar that could not be downloaded, on a machine with no C compiler to
    /// build it: `why` says what went wrong with the download.
    #[error("couldn't download the {name} grammar ({why}); install a C compiler: {hint}")]
    NoGrammar {
        name: String,
        why: String,
        hint: String,
    },
    #[error("grammar {name} did not compile: {stderr}")]
    GrammarBuild { name: String, stderr: String },
    #[error("grammar {name} could not be loaded: {why}")]
    GrammarLoad { name: String, why: String },
    #[error("grammar {name} has ABI {abi}; this sorcerer reads {min}–{max}")]
    GrammarAbi {
        name: String,
        abi: usize,
        min: usize,
        max: usize,
    },
    #[error("query {file}: {why}")]
    Query { file: String, why: String },
    #[error("{} is not UTF-8 text", path.display())]
    NotText { path: PathBuf },
    #[error("git: {why}")]
    Git { why: String },
    #[error("{} cannot be read ({why}); it is left as it is, and nothing is written until it is fixed or moved aside", path.display())]
    StoreUnreadable { path: PathBuf, why: String },
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// A failed read or write, with the path it was about so the message can name it.
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Error {
        Error::Io {
            path: path.into(),
            source,
        }
    }
}

/// Whether a command failed only because whoever reads its output stopped reading (a closed
/// pipe, as in `spellbook show crud | head`). That is not a failure to report: the command
/// ends quietly with exit 0.
///
/// Example: a write that fails with `BrokenPipe` is one; "no project at /tmp" is not.
pub fn reader_hung_up(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::BrokenPipe)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_pipe_is_a_reader_that_hung_up() {
        let closed = anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::BrokenPipe));
        assert!(reader_hung_up(&closed));
        assert!(reader_hung_up(&closed.context("writing the table")));
        assert!(!reader_hung_up(&anyhow::anyhow!("no project")));
    }
}
