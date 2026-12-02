//! The fixes a finding offers (a query): each fix of its rule with the inputs the finding settles
//! and the ones still to ask. Used by `check --json`, the editor's code actions and `fix`.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use crate::domain::finding::{Finding, OWNED_STALE, REGION_NOT_SET_UP, REGION_STALE};
use crate::domain::fix::{FixBuiltins, fix_inputs, fix_label};
use crate::domain::generator::Generator;
use crate::domain::inputs::{Given, InputStop};
use crate::domain::rule::Rule;
use crate::domain::timestamp::Timestamp;
use crate::ports::generators::Generators;
use crate::usecases::choices_for::{InputSources, Resolved, resolve_inputs};
use crate::usecases::sync_regions::SYNC_GENERATOR;

/// The label of the fix an owned file out of date offers.
const WRITE_IT_AGAIN: &str = "Write it again";

/// One fix offered for a finding: which of the rule's fixes (from 1), what it shows, its
/// generator, the inputs the finding settles and the inputs still to ask.
///
/// Example: `{ index: 1, label: "Use a port the service has", generator: "use-port", inputs:
/// { app: "bistro", service: "booking", kind: "commands", unit: "close_table" }, missing:
/// ["port"] }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FixOffer {
    pub index: usize,
    pub label: String,
    pub generator: String,
    pub inputs: BTreeMap<String, String>,
    pub missing: Vec<String>,
}

/// The rule's fixes for a finding in `file` whose node's text is `node_text`, best first. A fix
/// whose generator does not load is left out (the generator's own problem says why). The
/// project's root folder gives the built-in `project` a default may read, so an input whose
/// default reads it is not asked.
pub fn fixes_for(
    sources: &InputSources,
    generators: &dyn Generators,
    project_root: &Path,
    rule: &Rule,
    file: &str,
    node_text: &str,
) -> Vec<FixOffer> {
    let slots = rule.files.matches(file).unwrap_or_default();
    let builtins = FixBuiltins::of(file, &slots, node_text);
    rule.fixes
        .iter()
        .enumerate()
        .filter_map(|(at, fix)| {
            let Some(Ok(generator)) = generators.named(&fix.generator) else {
                return None;
            };
            let given = fix_inputs(fix, &builtins).ok()?;
            Some(FixOffer {
                index: at + 1,
                label: fix_label(fix, &generator.name, &builtins).ok()?,
                generator: fix.generator.clone(),
                missing: missing_inputs(
                    sources,
                    &generator,
                    &given.with_project_folder(project_root),
                ),
                inputs: given.0,
            })
        })
        .collect()
}

/// The fix a region's or an owned file's finding offers, built in: `sync` with the region and
/// the file (and `mode = init` for a region not set up), or for an owned file out of date,
/// "Write it again" with the file. A broken marker pair offers none, nor does an owned file sync
/// leaves: each is fixed by hand.
///
/// Example: `region-stale` on `src/booking/queries/mod.rs` offers `{ index: 1, label: "Sync
/// region modules", generator: "sync", inputs: { region: "modules", file:
/// "src/booking/queries/mod.rs" }, missing: [] }`.
pub fn built_in_fix_offer(finding: &Finding) -> Option<FixOffer> {
    if finding.rule == OWNED_STALE {
        return Some(FixOffer {
            index: 1,
            label: WRITE_IT_AGAIN.into(),
            generator: SYNC_GENERATOR.into(),
            inputs: BTreeMap::from([("file".to_string(), finding.file.clone())]),
            missing: Vec::new(),
        });
    }
    let region = &finding.region.as_ref()?.region;
    let mut inputs = BTreeMap::from([
        ("region".to_string(), region.clone()),
        ("file".to_string(), finding.file.clone()),
    ]);
    let label = match finding.rule.as_str() {
        REGION_STALE => format!("Sync region {region}"),
        REGION_NOT_SET_UP => {
            inputs.insert("mode".into(), "init".into());
            format!("Set up region {region}")
        }
        _ => return None,
    };
    Some(FixOffer {
        index: 1,
        label,
        generator: SYNC_GENERATOR.into(),
        inputs,
        missing: Vec::new(),
    })
}

/// The inputs still to ask after the given ones, in the generator's order: each input the
/// project does not decide (an enum with one choice is decided). Found by resolving, and when an
/// input is missing, standing in its first choice (or a name) to find the next.
fn missing_inputs(sources: &InputSources, generator: &Generator, given: &Given) -> Vec<String> {
    // any time stands in for the plan's: only the inputs a person gives are asked
    let mut asked = given.with_timestamp(Timestamp::at(chrono::DateTime::UNIX_EPOCH));
    let mut missing = Vec::new();
    for _ in 0..generator.inputs.len() {
        match resolve_inputs(sources, generator, &asked) {
            Resolved::Stop(InputStop::Missing { input, choices, .. }) => {
                let stand_in = choices.first().cloned().unwrap_or_else(|| "x".into());
                asked.0.insert(input.clone(), stand_in);
                missing.push(input);
            }
            _ => break,
        }
    }
    missing
}
