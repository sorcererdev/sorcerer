//! `conjure FILE:LINE[-END]`: conjures one change at the place and prints it. Nothing is
//! written to the project; the writer's call is recorded in the ledger, and no change record
//! is kept (records are of editor use). The text the command prints is built last in the file.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use similar::TextDiff;
use sorcerer_core::adapters::platform::paths::canonical;
use sorcerer_core::domain::fences::Fences;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::project::Project;
use sorcerer_core::domain::unit::Span;

use super::RunArgs;
use crate::adapters::wiring::{Wire, Wired};
use crate::domain::config::ConjureConfig;
use crate::domain::record::Attempt;
use crate::domain::retry_drops::{CheckedDrop, quiet_drops_text, said_drops_text};
use crate::domain::scry_notes::FindingsRead;
use crate::domain::spellbook_findings::RulesOutcome;
use crate::usecases::conjure_change::{
    ChangeDeps, ChangeRequest, ChangedFile, ConjuredChange, conjure_change,
};

/// Conjures at the place the arguments name and prints the change; the exit code is 0, or 2
/// when no change could be conjured (outside a unit, the day spent, the writer failed).
#[allow(clippy::too_many_arguments)]
pub(super) fn conjure_here(
    args: &RunArgs,
    cwd: &Path,
    project: Project,
    config: &ConjureConfig,
    attempt: Attempt,
    wire: Wire,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let asked = Asked::of(args)?;
    let wired = wire(project, config, attempt)?;
    let place = asked.place(cwd, &wired)?;
    let fences = Fences::for_project(&wired.project)?;
    let cancel = sorcerer_core::Cancel::default();
    let deps = ChangeDeps {
        project: &wired.project,
        view: &*wired.view,
        context: &*wired.context,
        fences: &fences,
        config,
        writer: &*wired.writer,
        checker: &*wired.checker,
        decider: wired.decider.as_deref(),
        ledger: &*wired.ledger,
        clock: &*wired.clock,
        cancel: &cancel,
        name_case: wired.name_case,
    };
    let request = ChangeRequest {
        file: place.file,
        line: place.line,
        selection: place.selection,
        finding: args.finding.clone(),
        attempt,
        situation: None,
    };
    match conjure_change(&request, &deps) {
        Ok(change) => {
            print_change(&change, wired.writer.model(), args.patch, out, err)?;
            Ok(0)
        }
        Err(refused) => {
            writeln!(err, "{}", refused.text())?;
            Ok(2)
        }
    }
}

/// Prints the change. With `--patch` the patch alone goes to `out` and the rest of the text
/// (goal, whether each file parses, cost) to `err`, so `conjure … --patch | git apply` works.
fn print_change(
    change: &ConjuredChange,
    model: &str,
    patch: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    if patch {
        write!(out, "{}", patch_text(change))?;
        write!(err, "{}", change_text(change, model, Diffs::Left))?;
    } else {
        write!(out, "{}", change_text(change, model, Diffs::Shown))?;
    }
    Ok(())
}

/// Where the person asked to conjure: a place they typed, or only a scry finding, whose own
/// place is then used.
enum Asked {
    Typed(Place),
    Finding(String),
}

impl Asked {
    /// A typed place wins; with none, `--finding ID` stands for the finding's place. With
    /// neither there is nowhere to conjure.
    fn of(args: &RunArgs) -> Result<Asked> {
        match (&args.target, &args.finding) {
            (Some(target), _) => Ok(Asked::Typed(Place::parse(target)?)),
            (None, Some(id)) => Ok(Asked::Finding(id.clone())),
            (None, None) => bail!("give a place to conjure at: FILE:LINE (see --help)"),
        }
    }

    /// The place with its file relative to the project's root. A finding's place is where
    /// scry stored it: its file, and the first line of its lines.
    fn place(&self, cwd: &Path, wired: &Wired) -> Result<Place> {
        match self {
            Asked::Typed(place) => Ok(Place {
                file: project_relative(&wired.project, cwd, &place.file)?,
                line: place.line,
                selection: place.selection,
            }),
            Asked::Finding(id) => place_of_finding(id, wired),
        }
    }
}

/// The place scry stored for a finding. A finding scry does not have is an error naming it.
fn place_of_finding(id: &str, wired: &Wired) -> Result<Place> {
    let findings = match wired.context.scry_findings() {
        FindingsRead::Found(findings) => findings,
        FindingsRead::NoFile | FindingsRead::OtherVersion(_) => Vec::new(),
    };
    let finding = findings
        .iter()
        .find(|finding| finding.id == id)
        .ok_or_else(|| anyhow!("no finding `{id}` in scry's findings"))?;
    Ok(Place {
        file: finding.place.file.clone(),
        line: finding.place.lines.start,
        selection: None,
    })
}

/// A place as typed: `src/cart.py:12` or `src/cart.py:12-20`.
#[derive(Debug, PartialEq, Eq)]
struct Place {
    file: PathBuf,
    /// The cursor's line: the one given, or the first of a range.
    line: u32,
    selection: Option<Span>,
}

impl Place {
    /// Reads `FILE:LINE` or `FILE:START-END`; the colon that counts is the last one, so a
    /// Windows path with a drive letter works.
    fn parse(text: &str) -> Result<Place> {
        let not_a_place = || anyhow!("`{text}` is not a place: write FILE:LINE or FILE:START-END");
        let (file, lines) = text.rsplit_once(':').ok_or_else(not_a_place)?;
        let (start, end) = match lines.split_once('-') {
            Some((start, end)) => (start, Some(end)),
            None => (lines, None),
        };
        let line: u32 = start.parse().map_err(|_| not_a_place())?;
        let selection = match end {
            None => None,
            Some(end) => Some(Span {
                start: line,
                end: end.parse().map_err(|_| not_a_place())?,
            }),
        };
        if file.is_empty() || line == 0 || selection.is_some_and(|s| s.end < s.start) {
            return Err(not_a_place());
        }
        Ok(Place {
            file: file.into(),
            line,
            selection,
        })
    }
}

/// The file as the project knows it: relative to the root. A file outside the project is an
/// error.
fn project_relative(project: &Project, cwd: &Path, file: &Path) -> Result<PathBuf> {
    let absolute = if file.is_absolute() {
        file.to_path_buf()
    } else {
        cwd.join(file)
    };
    let resolved =
        canonical(&absolute).with_context(|| format!("{} cannot be read", file.display()))?;
    match resolved.strip_prefix(&project.root) {
        Ok(relative) => Ok(relative.to_path_buf()),
        Err(_) => bail!("{} is outside the project", file.display()),
    }
}

// The command's text.

/// Whether the change's text carries each file's diff, or only whether it parses.
#[derive(Clone, Copy)]
enum Diffs {
    Shown,
    Left,
}

/// The change as one git-format patch (`diff --git`, `---`, `+++`, hunks) that `git apply`
/// takes. A file whose text did not change adds nothing.
fn patch_text(change: &ConjuredChange) -> String {
    change.files.iter().map(file_patch_text).collect()
}

fn file_patch_text(file: &ChangedFile) -> String {
    let path = forward_slashes(&file.path);
    let hunks = hunks_text(file);
    if hunks.is_empty() {
        return String::new();
    }
    let (mode, old_side) = if file.new {
        ("new file mode 100644\n", "/dev/null".to_string())
    } else {
        ("", format!("a/{path}"))
    };
    format!("diff --git a/{path} b/{path}\n{mode}--- {old_side}\n+++ b/{path}\n{hunks}")
}

fn hunks_text(file: &ChangedFile) -> String {
    let before = file.before.as_deref().unwrap_or("");
    TextDiff::from_lines(before, &file.after)
        .unified_diff()
        .context_radius(3)
        .to_string()
}

/// The change as the command prints it: its goal, each file's diff with whether it parses, the
/// paths not written, then the model, cost and time. A change with no files is `no change ·
/// <goal>`. With `Diffs::Left` a file is one line, `path: parses`, for the patch's companion text.
fn change_text(change: &ConjuredChange, model: &str, diffs: Diffs) -> String {
    let goal = change.goal.as_deref().unwrap_or("(no goal given)");
    let head = if change.files.is_empty() {
        format!("no change · {goal}\n")
    } else {
        format!("goal: {goal}\n")
    };
    let files: String = change
        .files
        .iter()
        .map(|file| match diffs {
            Diffs::Shown => file_text(file),
            Diffs::Left => format!("{}: {}\n", forward_slashes(&file.path), parses_text(file)),
        })
        .collect();
    format!(
        "{head}{}{}{files}{}{}",
        asked_again_text(&change.rules),
        retry_drops_text(&change.retry_drops),
        dropped_text(change),
        footer_text(change, model)
    )
}

fn file_text(file: &ChangedFile) -> String {
    let new = if file.new { " (new file)" } else { "" };
    let path = forward_slashes(&file.path);
    format!(
        "--- {path}{new}\n+++ {path}\n{}{}\n",
        hunks_text(file),
        parses_text(file)
    )
}

/// `parses`, `does not parse (line 12)`, or `not parsed (no grammar for this file)`.
fn parses_text(file: &ChangedFile) -> String {
    match (file.parsed, file.parse_errors.first()) {
        (false, _) => "not parsed (no grammar for this file)".into(),
        (true, None) => "parses".into(),
        (true, Some(line)) => format!("does not parse (line {line})"),
    }
}

/// `asked again: the first answer broke commands-use-ports (src/a.rs:36)`, when it did; or
/// `rules not checked: the check timed out`.
fn asked_again_text(rules: &RulesOutcome) -> String {
    let broken = match rules {
        RulesOutcome::AskedAgain(broken) => broken,
        RulesOutcome::NotChecked(why) => return format!("{why}\n"),
        _ => return String::new(),
    };
    let places: Vec<String> = broken
        .iter()
        .map(|finding| format!("{} ({}:{})", finding.rule, finding.file, finding.line))
        .collect();
    format!(
        "asked again: the first answer broke {}\n",
        places.join(", ")
    )
}

/// `dropped: std::fs::write in seat.rs (looks unintended)` and `dropped on purpose: …`, one
/// line each, when a rules retry dropped something of the first answer.
fn retry_drops_text(drops: &[CheckedDrop]) -> String {
    [said_drops_text(drops), quiet_drops_text(drops)]
        .iter()
        .filter(|line| !line.is_empty())
        .map(|line| format!("{line}\n"))
        .collect()
}

fn dropped_text(change: &ConjuredChange) -> String {
    if change.dropped.is_empty() {
        return String::new();
    }
    let paths: Vec<&str> = change
        .dropped
        .iter()
        .map(|(path, _)| path.as_str())
        .collect();
    format!("not written: {}\n", paths.join(", "))
}

/// `haiku · $0.001 · 4 s`.
fn footer_text(change: &ConjuredChange, model: &str) -> String {
    let cost = change.errand.cost_usd.unwrap_or(0.0);
    format!("{model} · ${cost:.3} · {:.0} s\n", change.errand.seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_a_file_and_a_line_or_a_range() {
        assert_eq!(
            Place::parse("src/a.txt:12").unwrap(),
            Place {
                file: "src/a.txt".into(),
                line: 12,
                selection: None
            }
        );
        assert_eq!(
            Place::parse("C:\\p\\a.txt:3-5").unwrap(),
            Place {
                file: "C:\\p\\a.txt".into(),
                line: 3,
                selection: Some(Span { start: 3, end: 5 })
            }
        );
        for bad in ["a.txt", "a.txt:x", ":3", "a.txt:0", "a.txt:5-3", "a.txt:3-"] {
            assert!(Place::parse(bad).is_err(), "{bad}");
        }
    }
}
