//! The fingerprint of the files a check covered: one SHA-256 over their paths and what each
//! read as, so any edit to one of them, or a file appearing or going, changes it. Each file
//! also has a fingerprint of its own ([`Fingerprint::of_one`]), so the checklist can name the
//! file that changed.

use sha2::{Digest, Sha256};

/// `sha256:` and 64 hex digits over files' paths and texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprint(String);

/// What one covered file read as.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileRead {
    Text(String),
    /// The file is not there. It differs from an empty file.
    Missing,
    /// The file is there but does not read as text (a binary fixture).
    Unreadable,
}

impl FileRead {
    /// One byte saying which it is, then the text with its length first.
    fn bytes(&self) -> Vec<u8> {
        match self {
            FileRead::Text(text) => [
                b"t".as_slice(),
                &(text.len() as u64).to_le_bytes(),
                text.as_bytes(),
            ]
            .concat(),
            FileRead::Missing => b"m".to_vec(),
            FileRead::Unreadable => b"u".to_vec(),
        }
    }
}

impl Fingerprint {
    /// The fingerprint of these files, each a path (from the project's root) and what it read
    /// as, taken in path order whatever order they come in. Each path and text is hashed with
    /// its length first, and each file with whether it was there, so no two different sets of
    /// files give the same input.
    ///
    /// Example: `[("a.rs", Text("x"))]` and `[("a.rs", Text("y"))]` differ, and so do
    /// `[("a.rs", Text(""))]` and `[("a.rs", Missing)]`; the same files in another order give
    /// the same fingerprint.
    pub fn of(files: &[(String, FileRead)]) -> Fingerprint {
        let mut sorted: Vec<&(String, FileRead)> = files.iter().collect();
        sorted.sort();
        let digest = sorted
            .into_iter()
            .fold(Sha256::new(), |hasher, (path, read)| {
                hasher
                    .chain_update((path.len() as u64).to_le_bytes())
                    .chain_update(path.as_bytes())
                    .chain_update(read.bytes())
            })
            .finalize();
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        Fingerprint(format!("sha256:{hex}"))
    }

    /// The fingerprint of one file: the same as [`Fingerprint::of`] over that file alone.
    ///
    /// Example: `of_one("a.rs", &Text("x"))` is `of(&[("a.rs", Text("x"))])`.
    pub fn of_one(path: &str, read: &FileRead) -> Fingerprint {
        Fingerprint::of(&[(path.to_string(), read.clone())])
    }

    /// As the record writes it: `sha256:…`.
    pub fn text(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(pairs: &[(&str, &str)]) -> Vec<(String, FileRead)> {
        pairs
            .iter()
            .map(|(path, text)| (path.to_string(), FileRead::Text(text.to_string())))
            .collect()
    }

    #[test]
    fn order_does_not_count_and_every_byte_does() {
        let one = Fingerprint::of(&files(&[("a", "b"), ("c", "")]));
        assert_eq!(one, Fingerprint::of(&files(&[("c", ""), ("a", "b")])));
        assert_ne!(one, Fingerprint::of(&files(&[("a", "bc"), ("c", "")])));
        assert_ne!(one, Fingerprint::of(&files(&[("ab", ""), ("c", "")])));
        assert!(one.text().starts_with("sha256:"));
        assert_eq!(one.text().len(), "sha256:".len() + 64);
    }

    #[test]
    fn one_file_alone_is_hashed_as_a_set_of_one() {
        let read = FileRead::Text("x".into());
        assert_eq!(
            Fingerprint::of_one("a", &read),
            Fingerprint::of(&files(&[("a", "x")]))
        );
        assert_ne!(
            Fingerprint::of_one("a", &read),
            Fingerprint::of_one("b", &read)
        );
    }

    #[test]
    fn a_missing_file_an_empty_one_and_an_unreadable_one_differ() {
        let empty = Fingerprint::of(&files(&[("a", "")]));
        let missing = Fingerprint::of(&[("a".to_string(), FileRead::Missing)]);
        let unreadable = Fingerprint::of(&[("a".to_string(), FileRead::Unreadable)]);
        assert_ne!(empty, missing);
        assert_ne!(empty, unreadable);
        assert_ne!(missing, unreadable);
    }
}
