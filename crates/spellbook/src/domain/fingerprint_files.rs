//! The fingerprint of the files a check covered: one SHA-256 over their paths and texts, so any
//! edit to one of them, or a file appearing or going, changes it.

use sha2::{Digest, Sha256};

/// `sha256:` and 64 hex digits over files' paths and texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprint(String);

impl Fingerprint {
    /// The fingerprint of these files, each a path (from the project's root) and its text (empty
    /// for a missing file), taken in path order whatever order they come in. Each path and text
    /// is hashed with its length first, so no two different sets of files give the same input.
    ///
    /// Example: `[("a.rs", "x")]` and `[("a.rs", "y")]` differ; `[("a", "b"), ("c", "")]` and
    /// `[("c", ""), ("a", "b")]` are the same.
    pub fn of(files: &[(String, String)]) -> Fingerprint {
        let mut sorted: Vec<&(String, String)> = files.iter().collect();
        sorted.sort();
        let digest = sorted
            .into_iter()
            .fold(Sha256::new(), |hasher, (path, text)| {
                hasher
                    .chain_update((path.len() as u64).to_le_bytes())
                    .chain_update(path.as_bytes())
                    .chain_update((text.len() as u64).to_le_bytes())
                    .chain_update(text.as_bytes())
            })
            .finalize();
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        Fingerprint(format!("sha256:{hex}"))
    }

    /// As the record writes it: `sha256:…`.
    pub fn text(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(path, text)| (path.to_string(), text.to_string()))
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
}
