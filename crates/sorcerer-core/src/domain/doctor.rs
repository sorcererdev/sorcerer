//! What one row of a product's `doctor` found, shared so every product's rows read alike.

/// What a row found: all is well, the product runs but the user should know something (with
/// how to fix it), or the product cannot do this part at all.
///
/// A `Warn` row is a notice: it prints as `warn` and never changes the exit code. For example
/// conjure's `test convention` row is `Warn("python has no test convention; …")` for a project
/// that has not said where its tests live.
#[derive(Debug, Clone, PartialEq)]
pub enum Finding {
    Ok(String),
    Warn(String),
    Fail(String),
}

impl Finding {
    /// Whether the row failed, which makes `doctor` exit 2. A warning does not.
    pub fn is_fail(&self) -> bool {
        matches!(self, Finding::Fail(_))
    }

    /// The row as printed after its name: `ok    claude (…)`, `warn  python has no …` or
    /// `FAIL  why`.
    pub fn text(&self) -> String {
        match self {
            Finding::Ok(found) => format!("ok    {found}"),
            Finding::Warn(why) => format!("warn  {why}"),
            Finding::Fail(why) => format!("FAIL  {why}"),
        }
    }
}

impl From<std::result::Result<String, String>> for Finding {
    fn from(result: std::result::Result<String, String>) -> Self {
        match result {
            Ok(found) => Finding::Ok(found),
            Err(why) => Finding::Fail(why),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_fail_fails_and_each_prints_its_word() {
        assert!(Finding::Fail("x".into()).is_fail());
        assert!(!Finding::Warn("x".into()).is_fail());
        assert!(!Finding::Ok("x".into()).is_fail());
        assert_eq!(Finding::Ok("a".into()).text(), "ok    a");
        assert_eq!(Finding::Warn("b".into()).text(), "warn  b");
        assert_eq!(Finding::Fail("c".into()).text(), "FAIL  c");
    }
}
