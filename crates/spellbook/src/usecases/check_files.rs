//! Checking files: each file's rules run, the allow comments read, the report kept.

use std::path::{Path, PathBuf};

use globset::{Glob, GlobSet, GlobSetBuilder};
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::ports::view::CodebaseView;
use sorcerer_core::{Error, Result};

use crate::domain::aggregate_record::{AggregateRecord, RecordProblem, record_problem_text};
use crate::domain::allow::{AllowComment, allow_comments, silencing};
use crate::domain::baseline::Baseline;
use crate::domain::finding::{
    ALLOW_WITHOUT_REASON, Finding, RECORD_UNREADABLE, RawFinding, UNKNOWN_RULE, fingerprint,
};
use crate::domain::plan::plan_stop_text;
use crate::domain::region::{REGIONS_FILE, Region};
use crate::domain::report::sort_findings;
use crate::domain::rule::{Rule, Severity, WrittenFor};
use crate::ports::clock::Clock;
use crate::ports::grammars::Grammars;
use crate::ports::records::Records;
use crate::ports::report_store::ReportStore;
use crate::ports::rule_runner::RuleRunner;
use crate::usecases::sync_regions::region_findings;

/// What checking reads and writes.
pub struct CheckDeps<'a> {
    pub view: &'a dyn CodebaseView,
    pub grammars: &'a dyn Grammars,
    pub runner: &'a dyn RuleRunner,
    pub report: &'a dyn ReportStore,
    pub clock: &'a dyn Clock,
    pub rules: &'a [Rule],
    /// The ids of the rules the project turned off: not run, but an allow comment may name them.
    pub off: &'a [String],
    /// `[spellbook] exclude`: globs of files no rule looks at.
    pub exclude: &'a [String],
    /// The owned regions whose blocks are checked with the rules.
    pub regions: &'a [Region],
    /// The findings recorded as known debt: each found again is marked existing.
    pub baseline: &'a Baseline,
    /// The aggregates' records, which say the files written for a shared aggregate.
    pub records: &'a dyn Records,
}

/// Checks the given files (relative to the root) and keeps the report's findings for just
/// those files. Returns their findings, by file then line.
///
/// Example: a command with `import sqlite3` on line 4 gives one `commands-use-ports` finding at
/// line 4; with `# spellbook:allow commands-use-ports — migration` above it, none.
pub fn check_files(deps: &CheckDeps, files: &[PathBuf]) -> Result<Vec<Finding>> {
    let found = findings_of_files(deps, files)?;
    let names: Vec<String> = files.iter().map(|file| forward_slashes(file)).collect();
    deps.report
        .replace_files(&names, found.clone(), deps.clock.now())?;
    Ok(found)
}

/// Every finding in the given files, nothing saved: the rules' and the regions', those the
/// baseline records marked existing.
pub(super) fn findings_of_files(deps: &CheckDeps, files: &[PathBuf]) -> Result<Vec<Finding>> {
    let names: Vec<String> = files.iter().map(|file| forward_slashes(file)).collect();
    let mut found = rule_findings_of_files(deps, files)?;
    found.extend(regions_out_of_step(deps, Some(&names))?);
    sort_findings(&mut found);
    Ok(deps.baseline.marked(found))
}

/// The rules' findings (and the allow comments' warnings) in the given files, unsorted, then a
/// warning on each record a rule's `except_written_for` could not read.
pub(super) fn rule_findings_of_files(deps: &CheckDeps, files: &[PathBuf]) -> Result<Vec<Finding>> {
    let excluded = excluded_files(deps.exclude)?;
    let written = WrittenForShared::read(deps);
    let mut found = Vec::new();
    for file in files {
        found.extend(findings_of_file(deps, &excluded, &written, file)?);
    }
    found.extend(written.broken_record_warnings());
    Ok(found)
}

/// The files the records list for a shared aggregate, and the records that could not be read,
/// when a rule skips such files; nothing is read when none does.
#[derive(Default)]
struct WrittenForShared {
    files: Vec<String>,
    /// Each broken record's path and problem, with the rules that skip such files.
    broken: Vec<(String, RecordProblem)>,
    skipping: Vec<String>,
}

impl WrittenForShared {
    /// Every `[steps.*].files` of every record saying `shared = true`; a broken record skips
    /// nothing (so its files are checked) and is kept to be reported.
    fn read(deps: &CheckDeps) -> WrittenForShared {
        let skipping: Vec<String> = deps
            .rules
            .iter()
            .filter(|rule| rule.except_written_for == Some(WrittenFor::SharedAggregate))
            .map(|rule| rule.id.clone())
            .collect();
        if skipping.is_empty() {
            return WrittenForShared::default();
        }
        let (read, broken): (Vec<_>, Vec<_>) = deps
            .records
            .all()
            .into_iter()
            .partition(|(_, record)| record.is_ok());
        WrittenForShared {
            files: read
                .into_iter()
                .filter_map(|(_, record)| record.ok())
                .filter(|record| record.shared)
                .flat_map(files_written)
                .collect(),
            broken: broken
                .into_iter()
                .filter_map(|(path, record)| Some((path, record.err()?)))
                .collect(),
            skipping,
        }
    }

    /// Whether the rule leaves this file alone.
    fn skips(&self, rule: &Rule, file: &str) -> bool {
        rule.except_written_for == Some(WrittenFor::SharedAggregate)
            && self.files.iter().any(|written| written == file)
    }

    /// A warning on each broken record: the rules that skip shared files check every file.
    fn broken_record_warnings(&self) -> Vec<Finding> {
        self.broken
            .iter()
            .map(|(path, problem)| Finding {
                fingerprint: fingerprint(RECORD_UNREADABLE, path),
                region: None,
                rule: RECORD_UNREADABLE.to_string(),
                file: path.clone(),
                line: 1,
                severity: Severity::Warn,
                message: record_unreadable_text(&self.skipping, problem),
                node_text: String::new(),
                existing: false,
            })
            .collect()
    }
}

/// Every file a record's steps created.
fn files_written(record: AggregateRecord) -> Vec<String> {
    record
        .steps
        .into_values()
        .flat_map(|run| run.files)
        .collect()
}

/// "commands-use-ports checks every file: the record cannot be read (unknown field `colour`, …)".
fn record_unreadable_text(rules: &[String], problem: &RecordProblem) -> String {
    let why = RecordProblem {
        file: String::new(),
        why: problem.why.clone(),
    };
    format!(
        "{} checks every file: the record cannot be read ({})",
        rules.join(", "),
        record_problem_text(&why)
    )
}

/// The findings of the regions in these files (every file when `None`); a region that cannot be
/// kept stops the check as a broken `regions.toml` does.
pub(super) fn regions_out_of_step(
    deps: &CheckDeps,
    files: Option<&[String]>,
) -> Result<Vec<Finding>> {
    if deps.regions.is_empty() {
        return Ok(Vec::new());
    }
    region_findings(deps.view, deps.grammars, deps.regions, files).map_err(|stop| Error::Config {
        file: PathBuf::from(REGIONS_FILE),
        why: plan_stop_text(&stop),
    })
}

fn excluded_files(globs: &[String]) -> Result<GlobSet> {
    let mut builder = GlobSetBuilder::new();
    for pattern in globs {
        let glob = Glob::new(pattern).map_err(|e| Error::Config {
            file: PathBuf::from(".sorcerer/config.toml"),
            why: format!("[spellbook] exclude: `{pattern}` is not a glob ({e})"),
        })?;
        builder.add(glob);
    }
    builder.build().map_err(|e| Error::Config {
        file: PathBuf::from(".sorcerer/config.toml"),
        why: format!("[spellbook] exclude: {e}"),
    })
}

/// One file: what its rules find, less what an allow comment silences, plus the warnings on
/// the allow comments themselves.
fn findings_of_file(
    deps: &CheckDeps,
    excluded: &GlobSet,
    written: &WrittenForShared,
    file: &Path,
) -> Result<Vec<Finding>> {
    let name = forward_slashes(file);
    if excluded.is_match(&name) {
        return Ok(Vec::new());
    }
    let Some(loaded) = deps.grammars.for_path(file)? else {
        return Ok(Vec::new());
    };
    let Ok(text) = deps.view.text(file) else {
        return Ok(Vec::new());
    };
    let rules_here: Vec<&Rule> = deps
        .rules
        .iter()
        .filter(|rule| rule.applies_to(&name) && !written.skips(rule, &name))
        .collect();
    let raw = if rules_here.is_empty() {
        Vec::new()
    } else {
        one_per_line(deps.runner.findings_in(file, &text, &rules_here)?)
    };
    let allows = match loaded.language.comment_marks() {
        Some(marks) => allow_comments(&deps.runner.comments_in(file, &text)?, &marks),
        None => Vec::new(),
    };
    let mut found = unsilenced(deps.rules, &name, &text, raw, &allows);
    found.extend(allow_warnings(deps, &name, &allows));
    Ok(found)
}

/// One finding a line for each rule.
fn one_per_line(mut raw: Vec<RawFinding>) -> Vec<RawFinding> {
    raw.sort_by(|a, b| (&a.rule, a.line).cmp(&(&b.rule, b.line)));
    raw.dedup_by(|a, b| a.rule == b.rule && a.line == b.line);
    raw
}

/// The findings no allow comment names, as findings of the file.
fn unsilenced(
    rules: &[Rule],
    file: &str,
    text: &str,
    raw: Vec<RawFinding>,
    allows: &[AllowComment],
) -> Vec<Finding> {
    raw.into_iter()
        .filter(|finding| silencing(allows, &finding.rule, finding.line).is_none())
        .filter_map(|finding| {
            let rule = rules.iter().find(|rule| rule.id == finding.rule)?;
            Some(Finding {
                fingerprint: finding.fingerprint(text),
                region: None,
                node_text: finding.node_text,
                rule: finding.rule,
                file: file.to_string(),
                line: finding.line,
                severity: rule.severity,
                message: rule.message.clone(),
                existing: false,
            })
        })
        .collect()
}

/// A warning on each allow comment that names no rule, and on each that gives no reason.
fn allow_warnings(deps: &CheckDeps, file: &str, allows: &[AllowComment]) -> Vec<Finding> {
    allows
        .iter()
        .filter_map(|allow| {
            let known = deps.rules.iter().any(|rule| rule.id == allow.rule)
                || deps.off.contains(&allow.rule);
            let (rule, message) = if !known {
                (UNKNOWN_RULE, unknown_rule_text(deps.rules, &allow.rule))
            } else if !allow.has_reason {
                (ALLOW_WITHOUT_REASON, no_reason_text(&allow.rule))
            } else {
                return None;
            };
            Some(Finding {
                fingerprint: fingerprint(rule, &allow.rule),
                region: None,
                rule: rule.to_string(),
                file: file.to_string(),
                line: allow.line,
                severity: Severity::Warn,
                message,
                node_text: String::new(),
                existing: false,
            })
        })
        .collect()
}

fn unknown_rule_text(rules: &[Rule], named: &str) -> String {
    let ids: Vec<&str> = rules.iter().map(|rule| rule.id.as_str()).collect();
    if ids.is_empty() {
        return format!("`spellbook:allow {named}` names no rule (this project has no rules)");
    }
    format!(
        "`spellbook:allow {named}` names no rule (the rules are: {})",
        ids.join(", ")
    )
}

fn no_reason_text(rule: &str) -> String {
    format!(
        "`spellbook:allow {rule}` gives no reason: write `spellbook:allow {rule} — why it is fine here`"
    )
}
