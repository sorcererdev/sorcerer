//! Token fingerprints: the same through what a formatter does (cargo fmt's joins and splits, a
//! trailing comma), different for any changed token, comment or string.
mod support;

use std::sync::Arc;

use sorcerer_core::domain::fingerprint::Fingerprint;
use sorcerer_core::domain::language::Loaded;
use sorcerer_core::domain::token_fingerprint::{TokenFingerprints, same_tokens};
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

/// A whole file as a template wrote it: a header comment, imports, a struct and a function.
const WHOLE_FILE: &str = "// spellbook:owned by stow.\nuse crate::a::B;\nuse crate::c::D;\n\npub struct Rows { pub a: B, pub d: D }\n\npub fn rows(a: B, d: D) -> Rows { Rows { a, d, } }\n";

/// The same file after cargo fmt: the struct and the function spread over lines, the trailing
/// comma moved.
const WHOLE_FILE_FORMATTED: &str = "// spellbook:owned by stow.\nuse crate::a::B;\nuse crate::c::D;\n\npub struct Rows {\n    pub a: B,\n    pub d: D,\n}\n\npub fn rows(a: B, d: D) -> Rows {\n    Rows { a, d }\n}\n";

#[test]
fn a_whole_file_reflowed_has_the_same_tokens() {
    let rust = loaded("rust");
    assert!(same_tokens(Some(&rust), WHOLE_FILE, WHOLE_FILE_FORMATTED).unwrap());
    let crlf = WHOLE_FILE_FORMATTED.replace('\n', "\r\n");
    assert!(same_tokens(Some(&rust), WHOLE_FILE, &crlf).unwrap());
    let python = loaded("python");
    let flat = "# made\ndef f(a, b):\n    return g(a, b)\n";
    let spread = "# made\r\ndef f(\r\n    a,\r\n    b,\r\n):\r\n    return g(\r\n        a,\r\n        b,\r\n    )\r\n";
    assert!(same_tokens(Some(&python), flat, spread).unwrap());
}

#[test]
fn what_layout_means_is_a_difference() {
    let python = loaded("python");
    let nested = "if x:\n    a()\n    b()\n";
    let moved_out = "if x:\n    a()\nb()\n";
    assert!(!same_tokens(Some(&python), nested, moved_out).unwrap());
    let rust = loaded("rust");
    let tuple = "fn f() -> (u8,) {\n    (1,)\n}\n";
    let not_a_tuple = "fn f() -> (u8) {\n    (1)\n}\n";
    assert!(!same_tokens(Some(&rust), tuple, not_a_tuple).unwrap());
}

#[test]
fn a_whole_file_with_a_changed_token_comment_or_string_differs() {
    let rust = loaded("rust");
    let renamed = WHOLE_FILE.replace("pub d: D", "pub e: D");
    let commented = WHOLE_FILE.replace("owned by stow", "owned by me");
    let with_string = "fn f() -> &'static str { \"a b\" }\n";
    let other_string = "fn f() -> &'static str { \"a  b\" }\n";
    let reordered = WHOLE_FILE.replace(
        "use crate::a::B;\nuse crate::c::D;",
        "use crate::c::D;\nuse crate::a::B;",
    );
    for (one, other) in [
        (WHOLE_FILE, renamed.as_str()),
        (WHOLE_FILE, commented.as_str()),
        (with_string, other_string),
        (WHOLE_FILE, reordered.as_str()),
    ] {
        assert!(!same_tokens(Some(&rust), one, other).unwrap(), "{other}");
    }
}

#[test]
fn a_file_of_no_language_is_compared_as_text_but_its_line_endings() {
    assert!(same_tokens(None, "a = 1\nb = 2\n", "a = 1\r\nb = 2\r\n").unwrap());
    assert!(!same_tokens(None, "a = 1\nb = 2\n", "a = 1\nb =  2\n").unwrap());
}
