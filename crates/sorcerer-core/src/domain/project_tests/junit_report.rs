//! Reading a JUnit XML report, the file many runners write when asked (`format = "junit-xml"`,
//! `report = "<path>"`). It is read once the run has ended; the output still streams as it
//! comes.
//!
//! Each `<testcase name="…">` is one test, reported by its `name` attribute: a `<failure>` or
//! `<error>` inside it is a failure (its `message` attribute and its text are the failure's
//! lines), a `<skipped>` is a test not run, anything else passed. The test's own
//! `<system-out>` and `<system-err>` are its output.

/// One test as the report says it went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedCase {
    /// The `name` attribute.
    pub name: String,
    pub outcome: ReportedOutcome,
    /// The failure's message and text, then the test's own output, line by line.
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportedOutcome {
    Passed,
    Failed,
    Skipped,
}

/// The tests of a JUnit XML report, in the report's order; an error is the reason the text is
/// not one (not XML, no `<testcase>` anywhere is not an error: a run of no test).
///
/// Example: `<testsuite><testcase name="t1"/><testcase name="t2"><failure message="boom"/>
/// </testcase></testsuite>` is `t1` passed and `t2` failed with the line `boom`.
pub fn reported_cases(xml: &str) -> Result<Vec<ReportedCase>, String> {
    let document = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    Ok(document
        .descendants()
        .filter(|node| node.has_tag_name("testcase"))
        .map(|case| ReportedCase {
            name: case.attribute("name").unwrap_or_default().to_string(),
            outcome: outcome_of(case),
            lines: lines_of(case),
        })
        .collect())
}

fn outcome_of(case: roxmltree::Node) -> ReportedOutcome {
    let has = |tag: &str| case.children().any(|child| child.has_tag_name(tag));
    match (has("failure") || has("error"), has("skipped")) {
        (true, _) => ReportedOutcome::Failed,
        (false, true) => ReportedOutcome::Skipped,
        (false, false) => ReportedOutcome::Passed,
    }
}

/// The failure's message attribute, then the text of each failure, error, system-out and
/// system-err inside the case, line by line, blank ends dropped.
fn lines_of(case: roxmltree::Node) -> Vec<String> {
    case.children()
        .filter(|child| {
            ["failure", "error", "system-out", "system-err"]
                .iter()
                .any(|tag| child.has_tag_name(*tag))
        })
        .flat_map(|child| {
            let message = child.attribute("message").map(str::to_string);
            let text = child
                .text()
                .unwrap_or_default()
                .trim_matches('\n')
                .to_string();
            message
                .into_iter()
                .chain((!text.trim().is_empty()).then_some(text))
        })
        .flat_map(|block| block.lines().map(str::to_string).collect::<Vec<_>>())
        .collect()
}
