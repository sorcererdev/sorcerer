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
/// The agent copies `old` from `Read`, which shows CRLF as LF, so `old` is looked for in the
/// text with its line endings read as LF; `new` is written in the file's own line endings (CRLF
/// when most of its lines end so), and the rest of the file is left byte for byte.
///
/// Example: `with_one_replaced("a\nb\n", "b\n", "c\n")` is `Ok("a\nc\n")`;
/// `with_one_replaced("a\r\nb\r\n", "a\nb", "x\ny")` is `Ok("x\r\ny\r\n")`;
/// `with_one_replaced("b\nb\n", "b", "c")` is `Err(FoundMoreThanOnce(2))`.
pub fn with_one_replaced(text: &str, old: &str, new: &str) -> Result<String, EditMissed> {
    let old = old.replace("\r\n", "\n");
    if old.is_empty() {
        return Err(EditMissed::NothingToFind);
    }
    let plain = PlainLines::of(text);
    let places = places_of(&plain.text, &old);
    match places.as_slice() {
        [] => Err(EditMissed::NotFound),
        [at] => {
            let (start, end) = (plain.in_text(*at), plain.in_text(at + old.len()));
            let new = in_the_files_line_endings(text, new);
            Ok(format!("{}{new}{}", &text[..start], &text[end..]))
        }
        more => Err(EditMissed::FoundMoreThanOnce(more.len())),
    }
}

/// A text with its CRLF line endings read as LF, and where each of its bytes starts in the
/// text (a LF that was CRLF starts at the CR, so a place found maps back whole), then the
/// text's end.
struct PlainLines {
    text: String,
    starts: Vec<usize>,
}

impl PlainLines {
    fn of(text: &str) -> PlainLines {
        let crlf_at = |at: usize| text.as_bytes().get(at..at + 2) == Some(b"\r\n".as_slice());
        let (bytes, starts): (Vec<u8>, Vec<usize>) = text
            .bytes()
            .enumerate()
            .filter(|(at, _)| !crlf_at(*at))
            .map(|(at, byte)| {
                let start = if at > 0 && crlf_at(at - 1) {
                    at - 1
                } else {
                    at
                };
                (byte, start)
            })
            .unzip();
        PlainLines {
            // only whole CRLF pairs lost their CR, so the bytes are still UTF-8
            text: String::from_utf8(bytes).unwrap_or_default(),
            starts: starts.into_iter().chain([text.len()]).collect(),
        }
    }

    /// Where the plain text's byte `at` starts in the text (its length: the text's end).
    fn in_text(&self, at: usize) -> usize {
        self.starts[at]
    }
}

/// `new` in the line endings of most of `text`'s lines: CRLF when more lines end in CRLF than
/// in LF alone, else LF.
fn in_the_files_line_endings(text: &str, new: &str) -> String {
    let crlf = text.matches("\r\n").count();
    let lf_alone = text.matches('\n').count() - crlf;
    let new = new.replace("\r\n", "\n");
    if crlf > lf_alone {
        new.replace('\n', "\r\n")
    } else {
        new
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
    fn a_crlf_text_is_searched_as_read_shows_it_and_keeps_its_line_endings() {
        assert_eq!(
            with_one_replaced("a\r\nb\r\nc\r\n", "a\nb\n", "x\ny\nz\n"),
            Ok("x\r\ny\r\nz\r\nc\r\n".into())
        );
        assert_eq!(
            with_one_replaced("a\r\nb\r\n", "b", "y"),
            Ok("a\r\ny\r\n".into())
        );
        assert_eq!(with_one_replaced("a\r\nb", "a\n", ""), Ok("b".into()));
        // a file of LF lines gets LF lines, whatever the agent sent
        assert_eq!(
            with_one_replaced("a\nb\n", "b", "x\r\ny"),
            Ok("a\nx\ny\n".into())
        );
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
