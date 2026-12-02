//! `spellbook sync [--init NAME | --own GENERATOR --set …] [--check] [--plan] [--json]`: writes
//! the owned files again and refreshes the owned regions, sets a region up, takes a generator's
//! owned files over, checks them, or shows the refresh.

use std::io::Write;

use anyhow::Result;
use serde_json::json;

use super::arguments::SyncArgs;
use crate::adapters::wiring::Wired;
use crate::domain::inputs::Given;
use crate::domain::plan::{FileStatus, Plan, PlanStop, PlannedFile, plan_stop_text};
use crate::ports::workspace::write_refused_text;
use crate::usecases::apply_plan::{AppliedGeneration, ChangesLanded, apply_plan};
use crate::usecases::sync_regions::{NO_REGIONS, SyncMode, SyncPlan, plan_sync};

use super::format::{columns, count, file_row, hunks_text, notes_text};

/// What the person asked `sync` for.
pub(super) struct SyncRequest {
    /// A refresh, a region to set up (`--init NAME`), or a generator to take over (`--own`).
    pub(super) mode: SyncMode,
    pub(super) check: bool,
    pub(super) only_plan: bool,
    pub(super) json: bool,
}

impl SyncRequest {
    /// The sync asked for on the command line: a refresh, `--init`, or `--own` with its `--set`
    /// pairs (the argument parser keeps `--init` and `--own` apart, and `--set` with `--own`).
    pub(super) fn of(asked: SyncArgs) -> Result<SyncRequest> {
        let mode = match (asked.init, asked.own) {
            (Some(name), _) => SyncMode::Init(name),
            (None, Some(generator)) => {
                let given = Given::from_pairs(&asked.set)
                    .map_err(|pair| anyhow::anyhow!("--set {pair}: write it as INPUT=VALUE"))?;
                SyncMode::Own { generator, given }
            }
            (None, None) => SyncMode::Refresh,
        };
        Ok(SyncRequest {
            mode,
            check: asked.check,
            only_plan: asked.plan,
            json: asked.json,
        })
    }
}

/// Plans the sync, then (1) under `--check` prints what is out of date or not set up and exits
/// 1 when anything is; (2) says the owned files and regions are up to date when there is
/// nothing to write; (3) under `--plan` prints the rows and each file's hunks; (4) else writes
/// it. The exit code is 0 when they are up to date or were brought up to date, 1 when the plan
/// stopped (broken markers, a refused write) or `--check` found work, 2 when it could not run (a
/// `regions.toml` or `owned.toml` that does not load, no region by that name).
pub(super) fn sync(
    wired: &Wired,
    request: &SyncRequest,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let planned = match plan_sync(&wired.plan_deps(), &request.mode) {
        Ok(planned) => planned,
        Err(stop) => return print_stop(&stop, request.json, out, err),
    };
    if request.check {
        return print_check(&planned, request.json, out);
    }
    if planned.plan.files.is_empty() {
        print_up_to_date(&planned, request.json, out)?;
        return Ok(0);
    }
    if request.only_plan {
        print_planned(&planned.plan, request.json, out)?;
        return Ok(0);
    }
    let applied = apply_plan(&wired.apply_deps(), planned.plan, ChangesLanded::NotYet)?;
    print_applied(&applied, request.json, out, err)
}

fn print_stop(
    stop: &PlanStop,
    as_json: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    writeln!(err, "spellbook: {}", plan_stop_text(stop))?;
    if as_json {
        writeln!(out, "{}", json!({ "stop": plan_stop_text(stop) }))?;
    }
    Ok(match stop {
        PlanStop::RegionsDoNotLoad(_)
        | PlanStop::RegionNotThere { .. }
        | PlanStop::OwnedFilesUnreadable(_) => 2,
        _ => 1,
    })
}

/// `--check`: a line for each owned file and block out of date, each region not set up and
/// each owned file left, then `nothing written (--check)`; or that everything is up to date.
fn print_check(planned: &SyncPlan, as_json: bool, out: &mut dyn Write) -> Result<i32> {
    let has_work = !planned.plan.files.is_empty() || !planned.plan.notes.is_empty();
    if as_json {
        writeln!(out, "{}", serde_json::to_string_pretty(&planned.plan)?)?;
        return Ok(i32::from(has_work));
    }
    if !has_work {
        write!(out, "{}", up_to_date_text(planned))?;
        return Ok(0);
    }
    for file in &planned.plan.files {
        writeln!(out, "{}", out_of_date_text(file))?;
    }
    write!(out, "{}", notes_text(&planned.plan))?;
    writeln!(out, "nothing written (--check)")?;
    Ok(1)
}

/// `region modules is out of date in src/a/mod.rs (+1 −0)  (run spellbook sync)`, or for an
/// owned file `src/x_rows.rs is out of date (+1 −1)  (run spellbook sync: spellbook owns it)`.
fn out_of_date_text(file: &PlannedFile) -> String {
    let counts = format!("+{} \u{2212}{}", file.added, file.removed);
    match (&file.owned, &file.region) {
        (Some(_), _) if file.status == FileStatus::New => format!(
            "{} is missing  (run spellbook sync: spellbook owns it)",
            file.path
        ),
        (Some(_), _) => format!(
            "{} is out of date ({counts})  (run spellbook sync: spellbook owns it)",
            file.path
        ),
        (None, region) => format!(
            "region {} is out of date in {} ({counts})  (run spellbook sync)",
            region.as_deref().unwrap_or_default(),
            file.path
        ),
    }
}

fn print_up_to_date(planned: &SyncPlan, as_json: bool, out: &mut dyn Write) -> Result<()> {
    if as_json {
        let report = json!({ "plan": planned.plan, "applied": false, "changed": [] });
        writeln!(out, "{}", serde_json::to_string_pretty(&report)?)?;
        return Ok(());
    }
    write!(out, "{}", up_to_date_text(planned))?;
    write!(out, "{}", notes_text(&planned.plan))?;
    Ok(())
}

/// `regions up to date (5 regions)`, `owned files up to date (1 file)`, both on one line
/// joined by `; `, or that the project keeps nothing.
fn up_to_date_text(planned: &SyncPlan) -> String {
    if planned.keeps_nothing() {
        return format!("{NO_REGIONS}\n");
    }
    let regions = (planned.blocks > 0 || planned.owned == 0).then(|| {
        format!(
            "regions up to date ({})",
            count(planned.blocks, "region", "regions")
        )
    });
    let owned = (planned.owned > 0).then(|| owned_up_to_date_text(planned));
    let parts: Vec<String> = regions.into_iter().chain(owned).collect();
    format!("{}\n", parts.join("; "))
}

/// `owned files up to date (2 files)`, or with some left (said in the notes below), `owned
/// files up to date (1 of 2; 1 left)`.
fn owned_up_to_date_text(planned: &SyncPlan) -> String {
    let left = planned.left.len();
    match left {
        0 => format!(
            "owned files up to date ({})",
            count(planned.owned, "file", "files")
        ),
        _ => format!(
            "owned files up to date ({} of {}; {left} left)",
            planned.owned - left,
            planned.owned
        ),
    }
}

fn print_planned(plan: &Plan, as_json: bool, out: &mut dyn Write) -> Result<()> {
    if as_json {
        writeln!(out, "{}", serde_json::to_string_pretty(plan)?)?;
        return Ok(());
    }
    write!(out, "{}", summary_text(plan))?;
    for file in &plan.files {
        write!(out, "{}", hunks_text(file))?;
    }
    writeln!(out, "nothing written (--plan)")?;
    Ok(())
}

fn print_applied(
    applied: &AppliedGeneration,
    as_json: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    if as_json {
        let report = json!({
            "plan": applied.plan,
            "applied": applied.refused.is_none(),
            "changed": applied.changed,
        });
        writeln!(out, "{}", serde_json::to_string_pretty(&report)?)?;
    } else {
        write!(out, "{}", summary_text(&applied.plan))?;
    }
    match &applied.refused {
        None => Ok(0),
        Some((path, refused)) => {
            writeln!(
                err,
                "spellbook: {path} was not written: {}",
                write_refused_text(refused)
            )?;
            Ok(1)
        }
    }
}

/// The sync in a few lines: how many files it changes, a row for each, and the notes.
///
/// Example:
/// ```text
/// sync (1 file changed)
///   ~ src/booking/queries/mod.rs  (region modules: +0 −1)
/// ```
fn summary_text(plan: &Plan) -> String {
    let rows: Vec<Vec<String>> = plan.files.iter().map(file_row).collect();
    format!(
        "sync ({} changed)\n{}{}",
        count(plan.files.len(), "file", "files"),
        columns("  ", &rows),
        notes_text(plan)
    )
}
