//! Token fingerprints: the same through what a formatter does (cargo fmt's joins and splits, a
//! trailing comma), different for any changed token, comment or string.
mod support;

use std::sync::Arc;

use sorcerer_core::domain::fingerprint::Fingerprint;
use sorcerer_core::domain::language::Loaded;
use sorcerer_core::domain::token_fingerprint::TokenFingerprints;
use sorcerer_core::domain::unit::units_of;

fn loaded(name: &str) -> Arc<Loaded> {
    support::languages_with_vendored_grammars()
        .load(name, &support::test_cache())
        .unwrap()
}

/// The ordinary and the token fingerprint of the unit named in the text.
fn fingerprints(lang: &Loaded, text: &str, name: &str) -> (Fingerprint, Fingerprint) {
    let units = units_of(lang, text).unwrap();
    let unit = units.iter().find(|unit| unit.name == name).unwrap();
    let tokens = TokenFingerprints::of_units(lang, text, &units).unwrap();
    (unit.fingerprint, tokens.of(unit).unwrap())
}

/// A handler as a generator wrote it.
const WRITTEN: &str = r#"async fn edit_cue(state: State, id: CueId) -> Result<Html<String>, AppError> {
    let options = CueFormOptions::from(
        cue_form_choices(
            state.exercise_repo.as_ref(),
            &user.id,
        )
        .await?,
    );
    let new_row = CueFormRow { form, errors, ..new_row };
    Ok(Html(render(new_row, "a b")?))
}
"#;

/// The same handler after cargo fmt: one call joined, a struct literal split.
const FORMATTED: &str = r#"async fn edit_cue(state: State, id: CueId) -> Result<Html<String>, AppError> {
    let options =
        CueFormOptions::from(cue_form_choices(state.exercise_repo.as_ref(), &user.id).await?);
    let new_row = CueFormRow {
        form,
        errors,
        ..new_row
    };
    Ok(Html(render(new_row, "a b")?))
}
"#;

#[test]
fn a_formatter_reflowing_a_unit_keeps_its_token_fingerprint() {
    let rust = loaded("rust");
    let (lines_written, tokens_written) = fingerprints(&rust, WRITTEN, "edit_cue");
    let (lines_formatted, tokens_formatted) = fingerprints(&rust, FORMATTED, "edit_cue");
    assert_ne!(
        lines_written, lines_formatted,
        "the ordinary fingerprint does not survive these joins"
    );
    assert_eq!(tokens_written, tokens_formatted);
}

#[test]
fn one_changed_token_changes_it() {
    let rust = loaded("rust");
    let (_, written) = fingerprints(&rust, WRITTEN, "edit_cue");
    let edited = FORMATTED.replace("&user.id", "&user.name");
    assert_ne!(fingerprints(&rust, &edited, "edit_cue").1, written);
}

#[test]
fn a_space_inside_a_string_or_a_comment_counts() {
    let rust = loaded("rust");
    let (_, written) = fingerprints(&rust, WRITTEN, "edit_cue");
    let string = WRITTEN.replace("\"a b\"", "\"ab\"");
    assert_ne!(fingerprints(&rust, &string, "edit_cue").1, written);
    let with_comment = "fn f() {\n    // one\n    g()\n}\n";
    let (_, one) = fingerprints(&rust, with_comment, "f");
    let (_, two) = fingerprints(&rust, &with_comment.replace("one", "two"), "f");
    assert_ne!(one, two);
}

#[test]
fn reindenting_keeps_it_in_another_language_too() {
    let python = loaded("python");
    let flat = "def f(a, b):\n    return g(a, b)\n";
    let spread = "def f(\n    a,\n    b,\n):\n    return g(\n        a,\n        b,\n    )\n";
    assert_eq!(
        fingerprints(&python, flat, "f").1,
        fingerprints(&python, spread, "f").1
    );
}
