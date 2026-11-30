#![allow(clippy::too_many_lines)]
mod support;

use sorcerer_core::adapters::platform::paths::link_to;
use std::path::Path;

use sorcerer_core::domain::fences::Fences;
use sorcerer_core::domain::project::Project;

fn fences(d: &Path) -> Fences {
    Fences::for_project(&Project::open(d).unwrap()).unwrap()
}

fn project() -> tempfile::TempDir {
    let d = support::git_project();
    support::write(d.path(), "src/a.py", "x = 1\n");
    support::write(d.path(), ".env", "SECRET=x\n");
    support::write(d.path(), "config/.env.local", "SECRET=y\n");
    support::write(d.path(), ".sorcerer/state/ledger.jsonl", "");
    d
}

#[test]
fn src_files_are_allowed() {
    let d = project();
    let f = fences(d.path());
    assert!(f.allows(Path::new("src/a.py")));
    assert!(f.allows(Path::new("src/not-yet-written.py")));
}

#[test]
fn env_templates_are_not_fenced_but_other_env_files_are() {
    let d = project();
    let f = fences(d.path());
    assert!(f.allows(Path::new(".env.example")));
    assert!(f.allows(Path::new("config/.env.sample")));
    assert!(f.allows(Path::new("app/.ENV.TEMPLATE")));
    assert!(!f.allows(Path::new(".env.example.local")));
    assert!(!f.allows(Path::new(".env.production")));
    assert!(!f.allows(Path::new(".env")));
}

#[test]
fn not_evidence_still_fences_an_env_template() {
    let d = project();
    let f = Fences::new(
        sorcerer_core::adapters::platform::paths::canonical(d.path()).unwrap(),
        &["**/.env.example".to_string()],
    )
    .unwrap();
    assert!(!f.allows(Path::new(".env.example")));
}

#[test]
fn env_files_anywhere_are_fenced() {
    let d = project();
    let f = fences(d.path());
    assert!(!f.allows(Path::new(".env")));
    assert!(!f.allows(Path::new("config/.env.local")));
    assert!(!f.allows(Path::new(".ENV")));
}

#[test]
fn the_sorcerer_and_git_dirs_are_fenced() {
    let d = project();
    let f = fences(d.path());
    assert!(!f.allows(Path::new(".sorcerer/state/ledger.jsonl")));
    assert!(!f.allows(Path::new(".git/config")));
}

#[test]
fn dot_dot_is_resolved_before_matching() {
    let d = project();
    let f = fences(d.path());
    assert!(!f.allows(Path::new("src/../.env")));
    assert!(!f.allows(Path::new("src/missing/../../.env")));
    assert!(!f.allows(Path::new("../outside.txt")));
}

#[test]
fn a_symlink_out_of_the_root_is_fenced() {
    let d = project();
    let outside = tempfile::TempDir::new().unwrap();
    std::fs::write(outside.path().join("hosts"), "x").unwrap();
    link_to(outside.path(), &d.path().join("src/link")).unwrap();
    let f = fences(d.path());
    assert!(!f.allows(Path::new("src/link/hosts")));
    assert!(!f.allows(Path::new("src/link")));
}

#[test]
fn a_symlink_inside_to_a_fenced_file_is_fenced() {
    let d = project();
    link_to(&d.path().join(".env"), &d.path().join("src/e")).unwrap();
    assert!(!fences(d.path()).allows(Path::new("src/e")));
}

#[test]
fn not_evidence_globs_are_fenced() {
    let d = project();
    support::write(
        d.path(),
        ".sorcerer/config.toml",
        "[model]\nnot_evidence = [\"docs/plans/**\"]\n",
    );
    support::write(d.path(), "docs/plans/p.md", "plan\n");
    let f = fences(d.path());
    assert!(!f.allows(Path::new("docs/plans/p.md")));
    assert!(f.patterns().contains(&"docs/plans/**".to_string()));
}

#[test]
fn an_absolute_path_is_judged_by_where_it_is() {
    let d = project();
    let f = fences(d.path());
    assert!(!f.allows(Path::new("/etc/hosts")));
    assert!(f.allows(&Project::open(d.path()).unwrap().root.join("src/a.py")));
}

#[test]
fn relative_gives_the_path_inside_the_root() {
    let d = project();
    let f = fences(d.path());
    assert_eq!(
        f.relative(Path::new("src/./a.py")).unwrap(),
        Path::new("src/a.py")
    );
    assert_eq!(f.relative(Path::new("../x")), None);
}

#[test]
fn a_dangling_symlink_is_fenced() {
    let d = project();
    let gone = tempfile::TempDir::new().unwrap();
    link_to(&gone.path().join("secret"), &d.path().join("src/dangling")).unwrap();
    assert!(!fences(d.path()).allows(Path::new("src/dangling")));
}

#[test]
fn a_directory_style_not_evidence_entry_fences_the_whole_directory() {
    let d = project();
    support::write(
        d.path(),
        ".sorcerer/config.toml",
        "[model]\nnot_evidence = [\"docs/plans\", \"notes/\"]\n",
    );
    support::write(d.path(), "docs/plans/p.md", "plan\n");
    support::write(d.path(), "notes/n.md", "n\n");
    let f = fences(d.path());
    assert!(!f.allows(Path::new("docs/plans/p.md")));
    assert!(!f.allows(Path::new("docs/plans")));
    assert!(!f.allows(Path::new("notes/n.md")));
    assert!(
        f.patterns().contains(&"docs/plans/**".to_string()),
        "{:?}",
        f.patterns()
    );
}

#[test]
fn fenced_links_lists_symlinks_out_of_the_root_or_onto_fenced_files() {
    let d = project();
    let outside = tempfile::TempDir::new().unwrap();
    link_to(outside.path(), &d.path().join("src/out")).unwrap();
    link_to(&d.path().join(".env"), &d.path().join("src/e")).unwrap();
    link_to(&d.path().join("src/a.py"), &d.path().join("src/ok")).unwrap();
    let mut links = fences(d.path()).fenced_links();
    links.sort();
    assert_eq!(
        links,
        vec![
            std::path::PathBuf::from("src/e"),
            std::path::PathBuf::from("src/out")
        ]
    );
}

/// The project with a note, sorcerer's config and its state.
fn project_with_notes() -> tempfile::TempDir {
    let d = project();
    support::write(d.path(), ".sorcerer/notes/plan.md", "## Plan\n");
    support::write(d.path(), ".sorcerer/config.toml", "");
    d
}

#[test]
fn only_the_state_is_fenced_in_the_sorcerer_dir() {
    let d = project_with_notes();
    support::write(d.path(), ".sorcerer/scry.toml", "context = \"c\"\n");
    let f = fences(d.path());
    for open in [
        ".sorcerer/notes/plan.md",
        ".sorcerer/notes/new-one.md",
        ".sorcerer/notes",
        ".sorcerer/config.toml",
        ".sorcerer/scry.toml",
        ".sorcerer/notes2/x.md",
    ] {
        assert!(f.allows(Path::new(open)), "{open} is read");
    }
    for fenced in [
        ".sorcerer/state",
        ".sorcerer/state/ledger.jsonl",
        ".sorcerer/state/notes/x.md",
        ".sorcerer/notes/../state/ledger.jsonl",
        ".sorcerer/notes/missing/../../state/ledger.jsonl",
    ] {
        assert!(!f.allows(Path::new(fenced)), "{fenced} is fenced");
    }
}

#[test]
fn the_other_fences_still_hold_inside_the_notes() {
    let d = project_with_notes();
    support::write(
        d.path(),
        ".sorcerer/config.toml",
        "[model]\nnot_evidence = [\".sorcerer/notes/private\"]\n",
    );
    support::write(d.path(), ".sorcerer/notes/.env", "SECRET=z\n");
    support::write(d.path(), ".sorcerer/notes/private/p.md", "p\n");
    let f = fences(d.path());
    assert!(!f.allows(Path::new(".sorcerer/notes/.env")));
    assert!(!f.allows(Path::new(".sorcerer/notes/private/p.md")));
    assert!(f.allows(Path::new(".sorcerer/notes/plan.md")));
}

#[test]
fn a_link_onto_the_state_dir_itself_is_fenced_and_named() {
    let d = project();
    link_to(
        &d.path().join(".sorcerer/state"),
        &d.path().join("src/memory"),
    )
    .unwrap();
    let f = fences(d.path());
    assert!(!f.allows(Path::new("src/memory")));
    assert!(!f.allows(Path::new("src/memory/ledger.jsonl")));
    assert_eq!(
        f.fenced_links(),
        vec![Path::new("src/memory").to_path_buf()]
    );
}

#[test]
fn a_link_in_the_notes_onto_a_fenced_place_stays_fenced_and_is_named() {
    let d = project_with_notes();
    link_to(
        &d.path().join(".sorcerer/state/ledger.jsonl"),
        &d.path().join(".sorcerer/notes/ledger.md"),
    )
    .unwrap();
    link_to(
        &d.path().join(".env"),
        &d.path().join(".sorcerer/notes/env.md"),
    )
    .unwrap();
    let f = fences(d.path());
    assert!(!f.allows(Path::new(".sorcerer/notes/ledger.md")));
    assert!(!f.allows(Path::new(".sorcerer/notes/env.md")));
    let mut links = f.fenced_links();
    links.sort();
    assert_eq!(
        links,
        vec![
            Path::new(".sorcerer/notes/env.md").to_path_buf(),
            Path::new(".sorcerer/notes/ledger.md").to_path_buf(),
        ]
    );
}

#[test]
fn a_notes_directory_that_is_a_link_into_the_state_or_out_is_fenced() {
    for target in ["state", "outside"] {
        let d = project();
        let outside = tempfile::TempDir::new().unwrap();
        std::fs::write(outside.path().join("ledger.jsonl"), "x").unwrap();
        let to = match target {
            "state" => d.path().join(".sorcerer/state"),
            _ => outside.path().to_path_buf(),
        };
        link_to(&to, &d.path().join(".sorcerer/notes")).unwrap();
        let f = fences(d.path());
        assert!(
            !f.allows(Path::new(".sorcerer/notes/ledger.jsonl")),
            "{target}"
        );
        assert!(!f.allows(Path::new(".sorcerer/notes")), "{target}");
        assert_eq!(
            f.fenced_links(),
            vec![Path::new(".sorcerer/notes").to_path_buf()],
            "{target}"
        );
    }
}

#[test]
fn a_model_is_told_the_fences() {
    let d = project();
    let described = fences(d.path()).described();
    assert_eq!(
        described,
        "**/.env*, .sorcerer/state, .sorcerer/state/**, .git/**"
    );
}

// ---- spellbook's folder: committed project config, read like any file ----

const GUIDE: &str = ".sorcerer/spellbook/generators/page/guidance/tagline.md";

fn project_with_spellbook() -> tempfile::TempDir {
    let d = project();
    support::write(d.path(), GUIDE, "# Taglines\n");
    support::write(
        d.path(),
        ".sorcerer/spellbook/model.toml",
        "roots = \"x\"\n",
    );
    d
}

#[test]
fn the_spellbook_folder_is_read_like_any_file() {
    let d = project_with_spellbook();
    let f = fences(d.path());
    assert!(f.allows(Path::new(GUIDE)));
    assert!(f.allows(Path::new(".sorcerer/spellbook/model.toml")));
    assert!(f.allows(Path::new(
        ".sorcerer/spellbook/records/workouts.workout.toml"
    )));
    for fenced in [
        ".sorcerer/state/ledger.jsonl",
        ".sorcerer/spellbook/../state/ledger.jsonl",
        ".sorcerer/spellbook/missing/../../state/ledger.jsonl",
    ] {
        assert!(!f.allows(Path::new(fenced)), "{fenced}");
    }
}

#[test]
fn the_other_fences_still_hold_inside_the_spellbook_folder() {
    let d = project_with_spellbook();
    support::write(
        d.path(),
        ".sorcerer/config.toml",
        "[model]\nnot_evidence = [\"**/guidance/**\"]\n",
    );
    support::write(d.path(), ".sorcerer/spellbook/.env", "SECRET=z\n");
    let f = fences(d.path());
    assert!(!f.allows(Path::new(".sorcerer/spellbook/.env")));
    assert!(!f.allows(Path::new(GUIDE)));
    assert!(f.allows(Path::new(".sorcerer/spellbook/model.toml")));
}

#[test]
fn a_link_in_the_spellbook_folder_onto_a_fenced_place_stays_fenced_and_is_named() {
    let d = project_with_spellbook();
    link_to(
        &d.path().join(".sorcerer/state/ledger.jsonl"),
        &d.path()
            .join(".sorcerer/spellbook/generators/page/guidance/ledger.md"),
    )
    .unwrap();
    let outside = tempfile::TempDir::new().unwrap();
    link_to(
        outside.path(),
        &d.path().join(".sorcerer/spellbook/records"),
    )
    .unwrap();
    let f = fences(d.path());
    assert!(!f.allows(Path::new(
        ".sorcerer/spellbook/generators/page/guidance/ledger.md"
    )));
    assert!(!f.allows(Path::new(
        ".sorcerer/spellbook/records/workouts.workout.toml"
    )));
    let mut links = f.fenced_links();
    links.sort();
    assert_eq!(
        links,
        vec![
            Path::new(".sorcerer/spellbook/generators/page/guidance/ledger.md").to_path_buf(),
            Path::new(".sorcerer/spellbook/records").to_path_buf(),
        ]
    );
}

#[test]
fn the_patterns_fence_only_the_state_in_the_sorcerer_dir() {
    let d = project_with_spellbook();
    let patterns = fences(d.path()).patterns();
    let in_sorcerer_dir: Vec<&String> = patterns
        .iter()
        .filter(|pattern| pattern.starts_with(".sorcerer"))
        .collect();
    assert_eq!(in_sorcerer_dir, [".sorcerer/state", ".sorcerer/state/**"]);
}
