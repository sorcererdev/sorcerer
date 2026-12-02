//! Checking files: each file's rules run, the allow comments read, the report kept.

use std::path::{Path, PathBuf};

use globset::{Glob, GlobSet, GlobSetBuilder};
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::ports::view::CodebaseView;
use sorcerer_core::{Error, Result};

use crate::domain::aggregate::SharedTarget;
use crate::domain::aggregate_record::{AggregateRecord, RecordProblem, record_problem_text};
use crate::domain::allow::{AllowComment, allow_comments, silencing};
use crate::domain::baseline::Baseline;
use crate::domain::finding::{
    ALLOW_WITHOUT_REASON, Finding, RECORD_STALE, RECORD_UNREADABLE, RawFinding, UNKNOWN_RULE,
    fingerprint,
};
use crate::domain::model_conventions::ModelConventions;
use crate::domain::owned_files::OWNED_FILES;
use crate::domain::plan::plan_stop_text;
use crate::domain::region::{REGIONS_FILE, Region};
use crate::domain::report::sort_findings;
use crate::domain::rule::{Rule, Severity, WrittenFor};
use crate::domain::tables::Tables;
use crate::ports::clock::Clock;
use crate::ports::grammars::Grammars;
use crate::ports::records::Records;
use crate::ports::report_store::ReportStore;
use crate::ports::rule_runner::RuleRunner;
use crate::ports::shapes::Shapes;
use crate::usecases::find_aggregates::{FoundAggregates, find_aggregates};
use crate::usecases::plan_generation::PlanDeps;
use crate::usecases::sync_owned::owned_findings;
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
    /// What reading the aggregates now needs, to confirm a record's `shared`.
    pub model: ModelSources<'a>,
    /// What writing the owned files again needs, to find those out of date; read over this
    /// check's view. `None` checks no owned file.
    pub owned: Option<PlanDeps<'a>>,
}

/// What reading the aggregates now needs: the shape reader, and `model.toml` with its tables
/// (`None` when the project has none, or they do not read).
#[derive(Clone, Copy)]
pub struct ModelSources<'a> {
    pub shapes: &'a dyn Shapes,
    pub read: Option<(&'a ModelConventions, &'a Tables)>,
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
    found.extend(owned_out_of_step(deps, Some(&names))?);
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

/// The files the records list for a shared aggregate, the records that could not be read and
/// those the model now disagrees with, when a rule skips such files; nothing is read when none
/// does.
#[derive(Default)]
struct WrittenForShared {
    files: Vec<String>,
    /// Each broken record's path and problem.
    broken: Vec<(String, RecordProblem)>,
    /// Each record saying shared that the model read now does not confirm: its path and why.
    stale: Vec<(String, String)>,
    /// The rules that skip such files.
    skipping: Vec<String>,
}

impl WrittenForShared {
    /// Every `[steps.*].files` of every record saying `shared = true` whose root the model read
    /// now also reads as shared (in that feature). A broken record, or a shared one the model
    /// does not confirm (the root changed, is gone, or the model cannot be read), skips nothing
    /// (so its files are checked) and is kept to be reported.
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
        let model = aggregates_now(deps);
        let (confirmed, stale): (Vec<_>, Vec<_>) = read
            .into_iter()
            .filter_map(|(path, record)| Some((path, record.ok()?)))
            .filter(|(_, record)| record.shared == Some(true))
            .map(|(path, record)| {
                let why = model_disagrees(model.as_ref(), &record);
                (path, record, why)
            })
            .partition(|(_, _, why)| why.is_none());
        WrittenForShared {
            files: confirmed
                .into_iter()
                .flat_map(|(_, record, _)| files_written(record))
                .collect(),
            stale: stale
                .into_iter()
                .filter_map(|(path, _, why)| Some((path, why?)))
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

    /// A warning on each broken record (the rules that skip shared files check every file) and
    /// on each stale one (they check its files).
    fn broken_record_warnings(&self) -> Vec<Finding> {
        let broken = self.broken.iter().map(|(path, problem)| {
            let message = record_unreadable_text(&self.skipping, problem);
            record_warning(RECORD_UNREADABLE, path, message)
        });
        let stale = self.stale.iter().map(|(path, why)| {
            let message = record_stale_text(&self.skipping, why);
            record_warning(RECORD_STALE, path, message)
        });
        broken.chain(stale).collect()
    }
}

/// A warning on a record's first line.
fn record_warning(rule: &str, path: &str, message: String) -> Finding {
    Finding {
        fingerprint: fingerprint(rule, path),
        region: None,
        rule: rule.to_string(),
        file: path.to_string(),
        line: 1,
        severity: Severity::Warn,
        message,
        node_text: String::new(),
        existing: false,
    }
}

/// The aggregates read now; `None` when the project has no `model.toml` or they cannot be read.
fn aggregates_now(deps: &CheckDeps) -> Option<FoundAggregates> {
    let (conventions, tables) = deps.model.read?;
    find_aggregates(deps.view, deps.model.shapes, conventions, tables).ok()
}

/// Why the model read now does not confirm that a record's root is shared; `None` when it does.
fn model_disagrees(model: Option<&FoundAggregates>, record: &AggregateRecord) -> Option<String> {
    let Some(model) = model else {
        return Some(model_unreadable_text(record));
    };
    let now = model
        .aggregates()
        .into_iter()
        .find(|found| found.name == record.root && found.feature == record.feature);
    match now {
        Some(found) if found.sharing == SharedTarget::Yes => None,
        Some(_) => Some(no_longer_shared_text(record)),
        None => Some(gone_text(record)),
    }
}

/// "the record says Exercise is shared, and the model reads it as one person's".
fn no_longer_shared_text(record: &AggregateRecord) -> String {
    format!(
        "the record says {} is shared, and the model reads it as one person's",
        record.root
    )
}

fn gone_text(record: &AggregateRecord) -> String {
    format!(
        "the record says {} is shared, and the model has no {} in {}",
        record.root, record.root, record.feature
    )
}

fn model_unreadable_text(record: &AggregateRecord) -> String {
    format!(
        "the record says {} is shared, and the model cannot be read to confirm it",
        record.root
    )
}

/// "user-scoped-sql checks these files: the record says Exercise is shared, and …".
fn record_stale_text(rules: &[String], why: &str) -> String {
    format!("{} checks these files: {why}", rules.join(", "))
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

/// The findings of the owned files among these files (every one when `None`), each written
/// again over this check's view; an `owned.toml` that does not read stops the check as a broken
/// `regions.toml` does.
pub(super) fn owned_out_of_step(
    deps: &CheckDeps,
    files: Option<&[String]>,
) -> Result<Vec<Finding>> {
    let Some(owned) = deps.owned else {
        return Ok(Vec::new());
    };
    let over_this_view = PlanDeps {
        view: deps.view,
        ..owned
    };
    owned_findings(&over_this_view, files).map_err(|stop| {
        let sentence = plan_stop_text(&stop);
        Error::Config {
            file: PathBuf::from(OWNED_FILES),
            // the sentence names the file already; the error names it once
            why: sentence
                .strip_prefix(&format!("{OWNED_FILES}: "))
                .map_or(sentence.clone(), str::to_string),
        }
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
