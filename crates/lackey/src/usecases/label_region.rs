//! The person's word on a region: a label (what it really was), a dismissal, or an overrule of
//! where its answer was placed. Each is a line of the corpus (`labels.jsonl`); a dismissal also
//! takes the region's mark away for good.

use sorcerer_core::Result;

use crate::domain::placement::Placement;
use crate::domain::region_record::{Label, PlacementLabel, RegionRecord};
use crate::domain::triage::Kind;
use crate::ports::clock::Clock;
use crate::ports::region_store::RegionStore;

/// Records what the person says the region was (`None`: nothing).
pub fn label_region(
    record: &RegionRecord,
    person: Option<Kind>,
    regions: &dyn RegionStore,
    clock: &dyn Clock,
) -> Result<()> {
    regions.label(&label_of(record, person, "label", clock))
}

/// Dismisses the region: never shown again at this text, and a line of the corpus.
pub fn dismiss_region(
    record: &RegionRecord,
    regions: &dyn RegionStore,
    clock: &dyn Clock,
) -> Result<()> {
    let dismissed = RegionRecord {
        dismissed: true,
        ..record.clone()
    };
    regions.put(std::slice::from_ref(&dismissed))?;
    regions.label(&label_of(record, None, "dismiss", clock))
}

/// Records that the person moved the region's answer (`Put inline`, `Move to a note`), with
/// how likely Jev found it inline: how the placement cut is tuned.
pub fn label_placement(
    record: &RegionRecord,
    person: Placement,
    regions: &dyn RegionStore,
    clock: &dyn Clock,
) -> Result<()> {
    let reply = record.reply.as_ref();
    let placement = PlacementLabel {
        asked: record.region.text.clone(),
        reply: reply.map(|reply| reply.text.clone()).unwrap_or_default(),
        jev_inline: reply
            .and_then(|reply| reply.placed.as_ref())
            .and_then(|placed| placed.jev_inline),
        person,
    };
    label_reply_placement(record, placement, regions, clock)
}

/// Records that the person moved a reply asked at the region: an answer to it
/// ([`label_placement`]), or a reply of the task its instruction started.
///
/// Example: *Move to a note* on a task's reply Jev wrote inline at 0.7 is a line with `how`
/// `move-to-note` and `placement.jev_inline` 0.7.
pub fn label_reply_placement(
    record: &RegionRecord,
    placement: PlacementLabel,
    regions: &dyn RegionStore,
    clock: &dyn Clock,
) -> Result<()> {
    let how = match placement.person {
        Placement::Inline => "put-inline",
        Placement::NewBuffer => "move-to-note",
    };
    regions.label(&Label {
        placement: Some(placement),
        ..label_of(record, None, how, clock)
    })
}

fn label_of(record: &RegionRecord, person: Option<Kind>, how: &str, clock: &dyn Clock) -> Label {
    Label {
        region: record.region.clone(),
        jev: record.triaged.jev_kind,
        acted_as: record.triaged.kind,
        person,
        how: how.into(),
        at: clock.now(),
        placement: None,
    }
}
