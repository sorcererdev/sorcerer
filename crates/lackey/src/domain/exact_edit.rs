//! An `edit_file` call's change: one exact piece of a file's text replaced, which the agent can
//! make without having the whole file.

/// Why an edit was not made, as the agent is told it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditMissed {
    /// The file does not exist: `edit_file` changes a file, `write_file` makes one.
    NoSuchFile,
    /// The text to replace is empty, so it names no place.
    NothingToFind,
    NotFound,
    /// The text to replace is in the file this many times, so which one is meant is unknown.
    FoundMoreThanOnce(usize),
}

impl EditMissed {
    /// The sentence the agent reads after `refused: <file>: `.
    ///
    /// Example: `FoundMoreThanOnce(3)` says `the text to replace is in the file 3 times; give
    /// enough of it to be found once`.
    pub fn text(self) -> String {
        match self {
            EditMissed::NoSuchFile => "there is no such file; use write_file for a new file".into(),
            EditMissed::NothingToFind => {
                "the text to replace is empty; give the lines to change".into()
            }
            EditMissed::NotFound => "the text to replace is not in the file".into(),
            EditMissed::FoundMoreThanOnce(times) => format!(
                "the text to replace is in the file {times} times; give enough of it to be found once"
            ),
        }
    }
}

/// The file's new text with `old` replaced by `new`, when `old` is in `text` exactly once
/// (counting places that overlap, so `aa` is twice in `aaa`).
///
/// Example: `with_one_replaced("a\nb\n", "b\n", "c\n")` is `Ok("a\nc\n")`;
/// `with_one_replaced("b\nb\n", "b", "c")` is `Err(FoundMoreThanOnce(2))`.
pub fn with_one_replaced(text: &str, old: &str, new: &str) -> Result<String, EditMissed> {
    if old.is_empty() {
        return Err(EditMissed::NothingToFind);
    }
    let places = places_of(text, old);
    match places.as_slice() {
        [] => Err(EditMissed::NotFound),
        [at] => Ok(format!("{}{new}{}", &text[..*at], &text[at + old.len()..])),
        more => Err(EditMissed::FoundMoreThanOnce(more.len())),
    }
}

/// Where `old` (not empty) starts in `text`, each place it does, overlapping ones too: each
/// search starts one character after the last place found.
fn places_of(text: &str, old: &str) -> Vec<usize> {
    std::iter::successors(text.find(old), |at| {
        let next = at + text[*at..].chars().next().map_or(1, char::len_utf8);
        text[next..].find(old).map(|found| next + found)
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_place_is_replaced() {
        assert_eq!(
            with_one_replaced("a\nb\n", "b\n", "c\n"),
            Ok("a\nc\n".into())
        );
        assert_eq!(with_one_replaced("ä b ö", "b", "x"), Ok("ä x ö".into()));
    }

    #[test]
    fn no_place_or_more_than_one_is_refused() {
        assert_eq!(with_one_replaced("a", "b", "c"), Err(EditMissed::NotFound));
        assert_eq!(
            with_one_replaced("aaa", "aa", "b"),
            Err(EditMissed::FoundMoreThanOnce(2))
        );
        assert_eq!(
            with_one_replaced("a", "", "b"),
            Err(EditMissed::NothingToFind)
        );
    }
}
