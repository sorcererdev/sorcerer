//! `spellbook init --update`: a project that took a pack at an older revision takes the pack's
//! newer files, keeps the ones the person changed, and names what it could not merge. The pack is
//! a local git repository made in a temporary folder, so nothing touches the network.

mod support;

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use sorcerer_core::adapters::env::MapEnv;
use sorcerer_core::domain::project::Project;
use spellbook::adapters::wiring::{Wired, wired};
use spellbook::cli::main_with;
use support::*;

/// Runs a command in a directory: the exit code, what it printed and what it said.
fn run(dir: &Path, rest: &[&str]) -> (i32, String, String) {
    let env = MapEnv::default().with_user_dirs(dir);
    let args: Vec<OsString> = std::iter::once("spellbook")
        .chain(rest.iter().copied())
        .map(OsString::from)
        .collect();
    let wire = |project: Project| -> sorcerer_core::Result<Wired> {
        wired(project, test_cache(), Arc::new(FixedClock::at_noon()))
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = main_with(args, dir, &env, &wire, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

/// Runs git in a folder, with no signing and a fixed author; what it printed.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args([
            "-c",
            "user.email=pack@example.com",
            "-c",
            "user.name=pack",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

/// A local pack named `web`, tagged `v1` and then `v2`.
///
/// v1: `config.toml`, `spellbook/rules.toml`, `spellbook/generators/a/generator.toml`,
/// `spellbook/old.toml` and `spellbook/shared.toml`.
/// v2: `rules.toml` and `shared.toml` changed, `old.toml` gone, a generator `b` and a sequence
/// added. `config.toml` and generator `a` are the same.
struct PackRepository {
    folder: tempfile::TempDir,
    v1: String,
    v2: String,
}

fn pack_repository() -> PackRepository {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    git(root, &["init", "-q"]);
    write_file(root, "pack.toml", "name = \"web\"\n");
    write_file(root, ".sorcerer/config.toml", "# pack config\n");
    write_file(root, ".sorcerer/spellbook/rules.toml", "# rules v1\n");
    write_file(
        root,
        ".sorcerer/spellbook/generators/a/generator.toml",
        "# a v1\n",
    );
    write_file(root, ".sorcerer/spellbook/old.toml", "# old\n");
    write_file(root, ".sorcerer/spellbook/shared.toml", "# shared v1\n");
    git(root, &["add", "-A", "-f"]);
    git(root, &["commit", "-q", "-m", "v1"]);
    git(root, &["tag", "v1"]);
    let v1 = git(root, &["rev-parse", "HEAD"]);
    write_file(root, ".sorcerer/spellbook/rules.toml", "# rules v2\n");
    write_file(root, ".sorcerer/spellbook/shared.toml", "# shared v2\n");
    std::fs::remove_file(root.join(".sorcerer/spellbook/old.toml")).unwrap();
    write_file(
        root,
        ".sorcerer/spellbook/generators/b/generator.toml",
        "# b v2\n",
    );
    write_file(
        root,
        ".sorcerer/spellbook/sequences/aggregate.toml",
        "# sequence v2\n",
    );
    git(root, &["add", "-A", "-f"]);
    git(root, &["commit", "-q", "-m", "v2"]);
    git(root, &["tag", "v2"]);
    let v2 = git(root, &["rev-parse", "HEAD"]);
    PackRepository { folder, v1, v2 }
}

impl PackRepository {
    fn at(&self, rev: &str) -> String {
        format!("{}@{rev}", self.folder.path().display())
    }
}

/// A project that took the pack at v1.
fn project_at_v1(pack: &PackRepository) -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    let (code, _, err) = run(project.path(), &["init", "--pack", &pack.at("v1")]);
    assert_eq!(code, 0, "{err}");
    project
}

fn read(project: &Path, rel: &str) -> String {
    std::fs::read_to_string(project.join(".sorcerer").join(rel)).unwrap()
}

fn recorded_rev(project: &Path) -> String {
    let record: toml::Table = read(project, "pack.toml").parse().unwrap();
    record["rev"].as_str().unwrap().to_string()
}

#[test]
fn update_replaces_untouched_files_and_records_the_new_revision() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    let (code, out, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(read(project.path(), "spellbook/rules.toml"), "# rules v2\n");
    assert_eq!(
        read(project.path(), "spellbook/shared.toml"),
        "# shared v2\n"
    );
    assert!(
        out.starts_with(&format!(
            "pack web updated from {} to {}:\n",
            &pack.v1[..12],
            &pack.v2[..12]
        )),
        "{out}"
    );
    assert!(
        out.contains("  ~ .sorcerer/spellbook/rules.toml  (updated)\n"),
        "{out}"
    );
    assert_eq!(recorded_rev(project.path()), pack.v2);
}

#[test]
fn update_adds_new_generators_and_sequences() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    let (code, out, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        read(project.path(), "spellbook/generators/b/generator.toml"),
        "# b v2\n"
    );
    assert_eq!(
        read(project.path(), "spellbook/sequences/aggregate.toml"),
        "# sequence v2\n"
    );
    assert!(
        out.contains("  + .sorcerer/spellbook/sequences/aggregate.toml  (new in the pack)\n"),
        "{out}"
    );
}

#[test]
fn update_keeps_edited_files_and_writes_pack_new() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    write_file(
        project.path(),
        ".sorcerer/spellbook/shared.toml",
        "# shared, mine\n",
    );
    write_file(
        project.path(),
        ".sorcerer/spellbook/generators/a/generator.toml",
        "# a, mine\n",
    );
    let (code, out, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        read(project.path(), "spellbook/shared.toml"),
        "# shared, mine\n"
    );
    assert_eq!(
        read(project.path(), "pack-new/spellbook/shared.toml"),
        "# shared v2\n"
    );
    assert!(
        out.contains(
            "  ! .sorcerer/spellbook/shared.toml  (changed here and in the pack: yours kept, the pack's in .sorcerer/pack-new/spellbook/shared.toml)\n"
        ),
        "{out}"
    );
    assert!(
        out.contains("1 file to merge by hand: compare it with its copy under .sorcerer/pack-new/"),
        "{out}"
    );
    // changed here only: kept, and nothing to say about it
    assert_eq!(
        read(project.path(), "spellbook/generators/a/generator.toml"),
        "# a, mine\n"
    );
    assert!(!out.contains("generators/a/"), "{out}");
    assert!(
        !project
            .path()
            .join(".sorcerer/pack-new/spellbook/generators/a/generator.toml")
            .exists()
    );
}

#[test]
fn update_removes_a_file_gone_from_the_pack_unless_it_was_edited() {
    let pack = pack_repository();
    let untouched = project_at_v1(&pack);
    let (code, out, err) = run(untouched.path(), &["init", "--update"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        !untouched
            .path()
            .join(".sorcerer/spellbook/old.toml")
            .exists()
    );
    assert!(
        out.contains("  - .sorcerer/spellbook/old.toml  (gone from the pack, removed)\n"),
        "{out}"
    );

    let edited = project_at_v1(&pack);
    write_file(edited.path(), ".sorcerer/spellbook/old.toml", "# mine\n");
    let (code, out, err) = run(edited.path(), &["init", "--update"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(read(edited.path(), "spellbook/old.toml"), "# mine\n");
    assert!(
        out.contains(
            "  ! .sorcerer/spellbook/old.toml  (changed here, gone from the pack: yours kept)\n"
        ),
        "{out}"
    );
}

#[test]
fn update_writes_the_packs_version_of_a_file_removed_here_and_changed_there() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    std::fs::remove_file(project.path().join(".sorcerer/spellbook/rules.toml")).unwrap();
    let (code, out, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        !project
            .path()
            .join(".sorcerer/spellbook/rules.toml")
            .exists()
    );
    assert_eq!(
        read(project.path(), "pack-new/spellbook/rules.toml"),
        "# rules v2\n"
    );
    assert!(
        out.contains(
            "  ! .sorcerer/spellbook/rules.toml  (removed here, changed in the pack: the pack's in .sorcerer/pack-new/spellbook/rules.toml)\n"
        ),
        "{out}"
    );
}

#[test]
fn update_leaves_records_and_state_alone() {
    let pack = pack_repository();
    // the pack itself ships a record and a state file at v2: neither reaches the project
    let root = pack.folder.path();
    write_file(root, ".sorcerer/spellbook/records/x.y.toml", "# pack's\n");
    write_file(root, ".sorcerer/state/remembered.json", "{\"pack\":1}\n");
    git(root, &["add", "-A", "-f"]);
    git(root, &["commit", "-q", "-m", "v3"]);
    let project = project_at_v1(&pack);
    write_file(
        project.path(),
        ".sorcerer/spellbook/records/workouts.workout.toml",
        "# mine\n",
    );
    write_file(project.path(), ".sorcerer/state/remembered.json", "{}\n");
    let (code, out, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        read(project.path(), "spellbook/records/workouts.workout.toml"),
        "# mine\n"
    );
    assert!(
        !project
            .path()
            .join(".sorcerer/spellbook/records/x.y.toml")
            .exists()
    );
    assert_eq!(read(project.path(), "state/remembered.json"), "{}\n");
    assert!(!out.contains("records/"), "{out}");
    assert!(!out.contains("state/"), "{out}");
}

#[test]
fn update_without_a_recorded_revision_stops_with_a_sentence() {
    let pack = pack_repository();
    let project = tempfile::tempdir().unwrap();
    write_file(project.path(), ".sorcerer/spellbook/rules.toml", "# mine\n");
    let (code, out, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        err,
        "spellbook: the project has no .sorcerer/pack.toml, so there is no pack revision to update from; `spellbook init --pack REPO[@REV]` installs a pack into a project without a spellbook (nothing was written)\n"
    );
    assert_eq!(read(project.path(), "spellbook/rules.toml"), "# mine\n");

    write_file(project.path(), ".sorcerer/pack.toml", "name = \"web\"\n");
    let address = pack.at("v2");
    let (code, _, err) = run(project.path(), &["init", "--update", "--pack", &address]);
    assert_eq!(code, 2);
    assert!(
        err.starts_with("spellbook: .sorcerer/pack.toml does not read as a pack record"),
        "{err}"
    );
}

#[test]
fn update_with_a_pack_address_takes_that_revision() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    let (code, out, err) = run(
        project.path(),
        &["init", "--update", "--pack", &pack.at("v1")],
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out,
        format!(
            "pack web is at {} already: nothing to update\n",
            &pack.v1[..12]
        )
    );
    let (code, _, err) = run(
        project.path(),
        &["init", "--update", "--pack", &pack.at("v2")],
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(recorded_rev(project.path()), pack.v2);
}

#[test]
fn an_unmerged_copy_is_kept_and_named_by_the_next_update() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    write_file(
        project.path(),
        ".sorcerer/spellbook/shared.toml",
        "# shared, mine\n",
    );
    let (code, _, err) = run(
        project.path(),
        &["init", "--update", "--pack", &pack.at("v2")],
    );
    assert_eq!(code, 0, "{err}");
    let copy = project
        .path()
        .join(".sorcerer/pack-new/spellbook/shared.toml");
    assert!(copy.exists());
    // the same revision again changes nothing, the copy included
    let (code, out, err) = run(
        project.path(),
        &["init", "--update", "--pack", &pack.at("v2")],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("nothing to update"), "{out}");
    assert!(copy.exists());
    // a newer revision that leaves shared.toml alone keeps the copy, and says so
    write_file(
        pack.folder.path(),
        ".sorcerer/spellbook/rules.toml",
        "# rules v3\n",
    );
    git(pack.folder.path(), &["commit", "-q", "-a", "-m", "v3"]);
    let (code, out, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("~ .sorcerer/spellbook/rules.toml"), "{out}");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "# shared v2\n");
    assert!(
        out.contains(
            "  ! .sorcerer/spellbook/shared.toml  (not merged since an earlier update: the pack's in .sorcerer/pack-new/spellbook/shared.toml)\n"
        ),
        "{out}"
    );
    assert!(out.contains("1 file to merge by hand"), "{out}");
}

#[test]
fn a_copy_the_person_took_is_cleared_by_the_next_update() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    write_file(
        project.path(),
        ".sorcerer/spellbook/shared.toml",
        "# shared, mine\n",
    );
    run(
        project.path(),
        &["init", "--update", "--pack", &pack.at("v2")],
    );
    // the person takes the pack's copy as it is
    write_file(
        project.path(),
        ".sorcerer/spellbook/shared.toml",
        "# shared v2\n",
    );
    write_file(
        pack.folder.path(),
        ".sorcerer/spellbook/rules.toml",
        "# rules v3\n",
    );
    git(pack.folder.path(), &["commit", "-q", "-a", "-m", "v3"]);
    let (code, out, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 0, "{err}");
    assert!(!project.path().join(".sorcerer/pack-new").exists(), "{out}");
    assert!(out.contains("next: spellbook list"), "{out}");
}

#[test]
fn line_endings_alone_are_not_a_change_here() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    write_file(
        project.path(),
        ".sorcerer/spellbook/rules.toml",
        "# rules v1\r\n",
    );
    write_file(project.path(), ".sorcerer/spellbook/old.toml", "# old\r\n");
    let (code, out, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("~ .sorcerer/spellbook/rules.toml  (updated)"),
        "{out}"
    );
    assert!(out.contains("- .sorcerer/spellbook/old.toml"), "{out}");
    // written back in the project's line endings
    assert_eq!(
        read(project.path(), "spellbook/rules.toml"),
        "# rules v2\r\n"
    );
}

#[test]
fn a_link_in_the_project_is_never_written_through() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("rules.toml");
    std::fs::write(&target, "# rules v1\n").unwrap();
    let rules = project.path().join(".sorcerer/spellbook/rules.toml");
    std::fs::remove_file(&rules).unwrap();
    sorcerer_core::adapters::platform::paths::link_to(&target, &rules).unwrap();
    let (code, _, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains(".sorcerer/spellbook/rules.toml is a link"),
        "{err}"
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "# rules v1\n");
    assert_eq!(recorded_rev(project.path()), pack.v1);
    assert!(project.path().join(".sorcerer/spellbook/old.toml").exists());
}

#[test]
fn a_folder_the_pack_turns_into_a_file_is_replaced() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    let root = pack.folder.path();
    git(
        root,
        &["rm", "-q", "-r", ".sorcerer/spellbook/generators/a"],
    );
    write_file(
        root,
        ".sorcerer/spellbook/generators/a",
        "# a, a file now\n",
    );
    git(root, &["add", "-A", "-f"]);
    git(root, &["commit", "-q", "-m", "v3"]);
    let (code, out, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(
        read(project.path(), "spellbook/generators/a"),
        "# a, a file now\n"
    );
}

/// The pack with a branch `feature`, one commit past v2, that is not the branch the clone opens on.
fn pack_with_a_second_branch() -> (PackRepository, String) {
    let pack = pack_repository();
    let root = pack.folder.path();
    git(root, &["checkout", "-q", "-b", "feature"]);
    write_file(root, ".sorcerer/spellbook/rules.toml", "# rules feature\n");
    git(root, &["add", "-A", "-f"]);
    git(root, &["commit", "-q", "-m", "feature"]);
    let tip = git(root, &["rev-parse", "HEAD"]);
    git(root, &["checkout", "-q", "-"]);
    (pack, tip)
}

#[test]
fn init_pack_takes_a_branch_that_is_not_the_default_and_records_its_commit() {
    let (pack, tip) = pack_with_a_second_branch();
    for address in [pack.at("feature"), pack.at("v1"), pack.at(&tip)] {
        let project = tempfile::tempdir().unwrap();
        let (code, _, err) = run(project.path(), &["init", "--pack", &address]);
        assert_eq!(code, 0, "{address}: {err}");
        let want = if address.ends_with("feature") || address.ends_with(&tip) {
            &tip
        } else {
            &pack.v1
        };
        assert_eq!(&recorded_rev(project.path()), want, "{address}");
    }
}

#[test]
fn update_with_a_pack_address_takes_a_branch_that_is_not_the_default() {
    let (pack, tip) = pack_with_a_second_branch();
    let project = project_at_v1(&pack);
    let (code, _, err) = run(
        project.path(),
        &["init", "--update", "--pack", &pack.at("feature")],
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(recorded_rev(project.path()), tip);
}

#[test]
fn a_revision_that_reads_as_an_option_is_refused() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    let (code, _, err) = run(
        project.path(),
        &["init", "--update", "--pack", &pack.at("-q")],
    );
    assert_eq!(code, 2, "{err}");
    assert_eq!(recorded_rev(project.path()), pack.v1);
}

#[test]
fn a_generator_gone_from_the_pack_leaves_no_empty_folder() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    let root = pack.folder.path();
    git(
        root,
        &["rm", "-q", "-r", ".sorcerer/spellbook/generators/a"],
    );
    git(root, &["commit", "-q", "-m", "v3"]);
    let (code, out, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains(
            "  - .sorcerer/spellbook/generators/a/generator.toml  (gone from the pack, removed)\n"
        ),
        "{out}"
    );
    let generators = project.path().join(".sorcerer/spellbook/generators");
    assert!(!generators.join("a").exists());
    assert!(generators.join("b").exists());
}

#[test]
fn an_update_that_brings_code_to_run_says_so() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    let root = pack.folder.path();
    write_file(
        root,
        ".sorcerer/config.toml",
        "[model.providers.mine]\nrunner = \"/x/run\"\n",
    );
    git(root, &["commit", "-q", "-a", "-m", "v3"]);
    let (code, out, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("~ .sorcerer/config.toml"), "{out}");
    assert!(
        out.contains(
            "the update changed what runs code in this project; read it before the editor runs it (spellbook trust --revoke stops that):\n  [model.providers.mine] runner = /x/run\n"
        ),
        "{out}"
    );
}

#[test]
fn a_copy_holding_a_merge_under_way_stops_an_update_that_changes_it_again() {
    let pack = pack_repository();
    let project = project_at_v1(&pack);
    write_file(
        project.path(),
        ".sorcerer/spellbook/shared.toml",
        "# shared, mine\n",
    );
    run(
        project.path(),
        &["init", "--update", "--pack", &pack.at("v2")],
    );
    write_file(
        project.path(),
        ".sorcerer/pack-new/spellbook/shared.toml",
        "# shared v2, half merged\n",
    );
    write_file(
        pack.folder.path(),
        ".sorcerer/spellbook/shared.toml",
        "# shared v3\n",
    );
    git(pack.folder.path(), &["commit", "-q", "-a", "-m", "v3"]);
    let (code, _, err) = run(project.path(), &["init", "--update"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains(".sorcerer/pack-new/spellbook/shared.toml holds your merging"),
        "{err}"
    );
    assert_eq!(
        read(project.path(), "pack-new/spellbook/shared.toml"),
        "# shared v2, half merged\n"
    );
    assert_eq!(recorded_rev(project.path()), pack.v2);
}
