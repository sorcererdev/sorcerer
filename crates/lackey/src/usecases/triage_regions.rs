//! Triage on idle: the person's changes to a file since the last look, cut into regions, each
//! new region classified (by a free rule, else by Jev in one batch, with the region's context:
//! the lines around it, its section, the session's changes), and kept.

use std::path::Path;
use std::sync::Arc;

use sorcerer_core::Cancel;
use sorcerer_core::ports::ledger::Ledger;
use sorcerer_models::ports::decider::Decider;

use crate::domain::budget::{spent_today, triage_allows, triage_spent_today};
use crate::domain::config::LackeyConfig;
use crate::domain::cutting::{persons_changed_lines, regions_of};
use crate::domain::region::Region;
use crate::domain::region_record::RegionRecord;
use crate::domain::triage::{Triaged, free_kind, questions_for, verdict_of};
use crate::domain::triage_context::{SessionDiffs, context_of, latest_change};
use crate::ports::clock::Clock;
use crate::ports::region_store::RegionStore;
use crate::ports::session_changes::SessionChanges;
use crate::ports::syntax::Syntax;

/// What triage runs with.
pub struct TriageDeps {
    pub syntax: Arc<dyn Syntax>,
    pub regions: Arc<dyn RegionStore>,
    /// Jev; none when its key is not set, and then only the free rules classify.
    pub decider: Option<Arc<dyn Decider>>,
    /// The session's changes, fenced files left out; none, and Jev reads only the file.
    pub session: Option<Arc<dyn SessionChanges>>,
    pub ledger: Arc<dyn Ledger>,
    pub clock: Arc<dyn Clock>,
    pub config: LackeyConfig,
}

/// A file's text at the last look and now, and the lines tools landed in it a moment ago.
pub struct Look<'a> {
    /// Relative to the root, with `/`.
    pub file: &'a str,
    pub before: &'a str,
    pub after: &'a str,
    /// Trimmed lines Sorcerer's servers landed in the file lately, in order: not the person's.
    pub landed_by_tools: &'a [String],
}

/// What a triage gives back.
pub struct Triage {
    /// The records of the regions now in the file that lackey acts on, old and new.
    pub acted_on: Vec<RegionRecord>,
    /// Whether Jev could read what it was asked.
    pub jev_window: JevWindow,
}

/// Whether what triage sent Jev fitted in what it can read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JevWindow {
    /// Jev read the request, or was not asked.
    Fitted,
    /// The request was larger than Jev can read, even with its long context: nothing it would
    /// have classified is kept, and the person is told (see `Server::triage`).
    Exceeded,
}

/// Classifies the regions the change makes and keeps them; gives back the records of the
/// regions now in the file that lackey acts on, old and new, and whether Jev could not read
/// the request.
///
/// 1. Cut: the lines the person changed (not a tool's, not reflowed or moved:
///    `persons_changed_lines`) over the file's shape (`regions_of`).
/// 2. A region already kept (same file, same text) is not asked again.
/// 3. A free rule classifies what it can (a stub is an instruction).
/// 4. The rest goes to Jev as one batch, each region with its context (`context_of`: the lines
///    around it, its section, the session's changes and this change), when the triage cap and
///    the day's cap allow; when they do not, or there is no Jev, the rest stays unclassified
///    (and is asked at its next change). A request larger than Jev can read keeps nothing
///    either, and the triage says so (`JevWindow::Exceeded`).
///
/// Example: a new sentence in a docstring is a hunk region; Jev says claim 0.91, addressed 0.82,
/// and it is kept as a claim to check on save.
pub fn triage_change(look: &Look, deps: &TriageDeps, cancel: &Cancel) -> Triage {
    let shape = deps.syntax.shape(Path::new(look.file), look.after);
    let changed = persons_changed_lines(look.before, look.after, look.landed_by_tools);
    let regions = regions_of(look.file, look.after, &changed, &shape);
    let unseen: Vec<Region> = regions
        .into_iter()
        .filter(|region| deps.regions.get(&region.id).is_none())
        .collect();
    let (by_rule, for_jev): (Vec<Region>, Vec<Region>) = unseen
        .into_iter()
        .partition(|region| free_kind(region).is_some());
    let now = deps.clock.now();
    let record = |region: Region, triaged| RegionRecord {
        region,
        triaged,
        reply: None,
        dismissed: false,
        at: now,
    };
    let mut records: Vec<RegionRecord> = by_rule
        .into_iter()
        .map(|region| {
            let triaged = free_kind(&region).expect("partitioned by the rule");
            record(region, triaged)
        })
        .collect();
    let asked = asked_of_jev(&for_jev, look, deps, cancel);
    let jev_window = match &asked {
        Ok(_) => JevWindow::Fitted,
        Err(TooLargeForJev) => JevWindow::Exceeded,
    };
    records.extend(
        asked
            .unwrap_or_default()
            .into_iter()
            .map(|(region, triaged)| record(region, triaged)),
    );
    let _ = deps.regions.put(&records);
    Triage {
        acted_on: acted_on_in(look.file, look.after, deps),
        jev_window,
    }
}

/// The regions Jev classified, each with its verdict; none when the caps or Jev say no. An
/// error only when the request is larger than Jev can read (`Error::TooLong`).
fn asked_of_jev(
    regions: &[Region],
    look: &Look,
    deps: &TriageDeps,
    cancel: &Cancel,
) -> Result<Vec<(Region, Triaged)>, TooLargeForJev> {
    let Some(decider) = &deps.decider else {
        return Ok(Vec::new());
    };
    if regions.is_empty() || !triage_affordable(deps) {
        return Ok(Vec::new());
    }
    let session = deps
        .session
        .as_ref()
        .map_or_else(SessionDiffs::default, |session| session.diffs(look.file));
    let latest = latest_change(look.file, look.before, look.after);
    let questions: Vec<_> = regions
        .iter()
        .flat_map(|region| {
            questions_for(region, &context_of(region, look.after, &session, &latest))
        })
        .collect();
    let answers = match decider.ask(&questions, cancel) {
        Ok(answers) => answers,
        Err(sorcerer_models::Error::TooLong { .. }) => return Err(TooLargeForJev),
        Err(_) => return Ok(Vec::new()),
    };
    Ok(regions
        .iter()
        .zip(answers.chunks(4))
        .map(|(region, four)| (region.clone(), verdict_of(four)))
        .collect())
}

/// The request was over what Jev can read, even with its long context.
struct TooLargeForJev;

fn triage_affordable(deps: &TriageDeps) -> bool {
    let errands = deps
        .ledger
        .read()
        .map(|rows| rows.errands)
        .unwrap_or_default();
    let (now, offset) = (deps.clock.now(), deps.clock.offset());
    triage_allows(
        triage_spent_today(&errands, now, offset),
        spent_today(&errands, now, offset),
        &deps.config,
    )
}

/// The kept records of the file that lackey acts on and whose text is still in it.
pub fn acted_on_in(file: &str, text: &str, deps: &TriageDeps) -> Vec<RegionRecord> {
    deps.regions
        .of_file(file)
        .into_iter()
        .filter(|record| record.acting_kind().is_some() && record.region.found_in(text).is_some())
        .collect()
}
