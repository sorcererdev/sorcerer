//! The built-in `timestamp` goes up in a project: generations applied in the same second still get
//! distinct, increasing timestamps, so migrations written back to back sort in the order they ran.
//! The clock here never moves (always 2026-11-22 12:00:00 UTC).

mod support;

use support::*;

/// A project with a generator that writes `migrations/TIMESTAMP_NAME.txt`.
fn migrations_project() -> (tempfile::TempDir, PlanRig) {
    let dir = bistro_project();
    write_generator(
        dir.path(),
        "migration",
        "name = \"Migration\"\nlanguage = \"python\"\n[inputs.name]\ntype = \"ident\"\nprompt = \"The name\"\n\
         [[edits]]\ncreate = \"migrations/{= timestamp =}_{= name =}.txt\"\ntext = \"{= name =}\"\n",
        &[],
    );
    let rig = PlanRig::new(dir.path());
    (dir, rig)
}

/// Plans and applies the migration generator, giving the path it wrote.
fn migration(rig: &PlanRig, inputs: &[(&str, &str)]) -> String {
    let applied = rig.apply(rig.plan("migration", inputs).unwrap());
    applied.written[0].clone()
}

#[test]
fn two_plans_in_the_same_second_get_distinct_increasing_timestamps() {
    let (_dir, rig) = migrations_project();
    let written = [
        migration(&rig, &[("name", "create_weigh_ins")]),
        migration(&rig, &[("name", "add_fields_to_weigh_ins")]),
        migration(&rig, &[("name", "add_index")]),
    ];
    assert_eq!(
        written,
        [
            "migrations/20261122120000_create_weigh_ins.txt",
            "migrations/20261122120001_add_fields_to_weigh_ins.txt",
            "migrations/20261122120002_add_index.txt",
        ]
    );
}

#[test]
fn a_timestamp_given_wins_and_is_not_kept() {
    let (_dir, rig) = migrations_project();
    let given = migration(&rig, &[("name", "pinned"), ("timestamp", "20990101000000")]);
    let next = migration(&rig, &[("name", "after")]);
    assert_eq!(
        [given.as_str(), next.as_str()],
        [
            "migrations/20990101000000_pinned.txt",
            "migrations/20261122120000_after.txt",
        ]
    );
}

#[test]
fn a_plan_never_applied_uses_up_no_timestamp() {
    let (_dir, rig) = migrations_project();
    rig.plan("migration", &[("name", "only_looked_at")])
        .unwrap();
    assert_eq!(
        migration(&rig, &[("name", "written")]),
        "migrations/20261122120000_written.txt"
    );
}

#[test]
fn the_last_timestamp_is_kept_in_the_state_folder() {
    let (dir, rig) = migrations_project();
    migration(&rig, &[("name", "first")]);
    let kept =
        std::fs::read_to_string(dir.path().join(".sorcerer/state/spellbook/timestamp")).unwrap();
    assert_eq!(kept, "20261122120000\n");
}
