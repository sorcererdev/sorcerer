//! Whether what lackey sent Jev fitted in what Jev can read. Nothing is ever cut to fit: a
//! request over Jev's window, even with its long context, fails as `Error::TooLong`, and the
//! step that asked says so instead of guessing.

use sorcerer_models::Error;

/// Whether what lackey sent Jev fitted in what it can read.
///
/// Example: a triage whose session's changes are 300,000 tokens is `Exceeded`; one Jev answered,
/// or did not need to be asked, is `Fitted`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JevWindow {
    /// Jev read the request, or was not asked.
    Fitted,
    /// The request was larger than Jev can read, even with its long context.
    Exceeded,
}

impl JevWindow {
    /// `Exceeded` for the error Jev gives a request it cannot read (`Error::TooLong`), `Fitted`
    /// for any other failure, which is not about size.
    pub fn of_failure(error: &Error) -> JevWindow {
        match error {
            Error::TooLong { .. } => JevWindow::Exceeded,
            _ => JevWindow::Fitted,
        }
    }
}
