//! Which generators could create a file that an enum's empty query looks for.

use regex::Regex;
use sorcerer_core::domain::templates::fill;

use crate::domain::generator::{Edit, Generator};
use crate::domain::inputs::{EmptyQuery, matcher_of};

/// A generator that could make a file the query looks for, and the inputs already known that it
/// takes, to give it on the command line.
///
/// Example: `{ generator: "port", inputs: [("feature", "progress")] }`, suggested as
/// `spellbook new port --set feature=progress`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Maker<'a> {
    pub generator: &'a str,
    pub inputs: Vec<(String, String)>,
}

/// The generators with a `create` path that could land where the query looks, each with the
/// known inputs it takes.
///
/// Each `create` path is first written out: its derived names replaced by their templates
/// (`{= dir =}/mod.rs` becomes `src/{= service|snake =}/mod.rs`), then the known inputs the
/// generator takes filled in (`src/booking/mod.rs`). A path with nothing left to fill must
/// match the glob and none of the paths the query leaves out. Otherwise the path and the glob
/// are compared a folder at a time, where a `{= … =}` stands for any name: a folder name must
/// fit the glob's (`*.rs` takes `mod.rs` and `{= port =}.rs`, not `{= page =}.html`), and a `**`
/// in the glob takes the rest. It is a guess from the paths' shape, not a promise that the
/// generator makes a file the query accepts.
///
/// Example: for `src/features/progress/ports/*.rs` without `src/features/progress/ports/mod.rs`,
/// with `feature = progress` known, a generator creating
/// `src/features/{= feature|snake =}/ports/{= port|snake =}.rs` is one, and one creating
/// `src/features/{= feature|snake =}/ports/mod.rs` is not: that file is the one left out.
pub fn generators_writing_to<'a>(
    query: &EmptyQuery,
    generators: &'a [Generator],
) -> Vec<Maker<'a>> {
    generators
        .iter()
        .filter(|generator| {
            generator.edits.iter().any(|edit| match edit {
                Edit::Create { path, .. } => {
                    could_land_there(query, &written_out(path, generator, query))
                }
                Edit::Insert { .. } => false,
            })
        })
        .map(|generator| Maker {
            generator: generator.id.as_str(),
            inputs: known_inputs_it_takes(query, generator),
        })
        .collect()
}

/// A `{= name|filters =}` placeholder, its name captured.
fn placeholder() -> Regex {
    Regex::new(r"\{=\s*(\w+)[^=]*=\}").expect("a fixed pattern")
}

/// The path with each derived name replaced by its template, until none is left (the derived
/// names may use each other), then each known input the generator takes filled in.
fn written_out(path: &str, generator: &Generator, query: &EmptyQuery) -> String {
    let placeholder = placeholder();
    let derived_written_out = (0..=generator.derive.len()).fold(path.to_string(), |path, _| {
        placeholder
            .replace_all(&path, |found: &regex::Captures| {
                match generator
                    .derive
                    .iter()
                    .find(|(derived, _)| *derived == found[1])
                {
                    Some((_, template)) => template.clone(),
                    None => found[0].to_string(),
                }
            })
            .into_owned()
    });
    let known = known_inputs_it_takes(query, generator);
    placeholder
        .replace_all(&derived_written_out, |found: &regex::Captures| {
            known
                .iter()
                .find(|(name, _)| *name == found[1])
                .and_then(|(name, value)| fill(&found[0], &[(name.as_str(), value.as_str())]).ok())
                .unwrap_or_else(|| found[0].to_string())
        })
        .into_owned()
}

/// The known inputs the generator declares too, in the generator's order.
fn known_inputs_it_takes(query: &EmptyQuery, generator: &Generator) -> Vec<(String, String)> {
    generator
        .inputs
        .iter()
        .filter_map(|(name, _)| Some((name.clone(), query.known.get(name)?.clone())))
        .collect()
}

/// Whether a file at the written-out path could be one the query finds.
fn could_land_there(query: &EmptyQuery, path: &str) -> bool {
    if path.contains("{=") {
        return could_be_the_same_place(&query.glob, path);
    }
    let matches = |glob: &str| matcher_of(glob).is_ok_and(|matcher| matcher.is_match(path));
    matches(&query.glob) && !query.exclude.iter().any(|glob| matches(glob))
}

/// Whether the glob and a path still holding placeholders could name the same place, a folder
/// at a time.
fn could_be_the_same_place(glob: &str, template_path: &str) -> bool {
    let mut glob_parts = glob.split('/');
    let mut path_parts = template_path.split('/');
    loop {
        match (glob_parts.next(), path_parts.next()) {
            (Some("**"), _) => return true,
            (Some(wanted), Some(written)) if could_be_the_same_name(wanted, written) => {}
            (None, None) => return true,
            _ => return false,
        }
    }
}

/// Whether one folder or file name of the glob (`*.rs`, `ports`) and one of the path
/// (`{= port =}.rs`, `ports`) could be the same name. When both are open, only what each says
/// for certain is compared: the text before the first gap and after the last one.
///
/// Example: `*.rs` and `{= model =}_repo.rs` could; `*.rs` and `{= page =}.html` could not, nor
/// can `ports` and `domain`.
fn could_be_the_same_name(wanted: &str, written: &str) -> bool {
    let wanted_is_open = wanted.contains(['*', '?', '[']);
    if !written.contains("{=") {
        return matcher_of(wanted).is_ok_and(|matcher| matcher.is_match(written));
    }
    if !wanted_is_open {
        return name_pattern(written).is_match(wanted);
    }
    let (wanted_head, wanted_tail) = fixed_ends(wanted, &['*', '?', '['], &['*', '?', ']']);
    let (written_head, written_tail) = fixed_ends(written, &['{'], &['}']);
    let heads_agree =
        wanted_head.starts_with(written_head) || written_head.starts_with(wanted_head);
    let tails_agree = wanted_tail.ends_with(written_tail) || written_tail.ends_with(wanted_tail);
    heads_agree && tails_agree
}

/// A name holding placeholders as a pattern: each placeholder any name, the rest as written.
fn name_pattern(written: &str) -> Regex {
    let pieces: Vec<String> = placeholder().split(written).map(regex::escape).collect();
    Regex::new(&format!("^{}$", pieces.join(".+"))).expect("escaped pieces")
}

/// The text before the first of `opens` and after the last of `closes`: the parts of a name
/// that stay as written whatever fills it.
///
/// Example: `{= model =}_repo.rs` has the head `` and the tail `_repo.rs`.
fn fixed_ends<'a>(name: &'a str, opens: &[char], closes: &[char]) -> (&'a str, &'a str) {
    let head = name.find(opens).map_or(name, |at| &name[..at]);
    let tail = name.rfind(closes).map_or(name, |at| &name[at + 1..]);
    (head, tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ports_query() -> EmptyQuery {
        EmptyQuery {
            glob: "src/features/progress/ports/*.txt".into(),
            exclude: vec!["src/features/progress/ports/mod.txt".into()],
            known: [("feature".to_string(), "progress".to_string())].into(),
        }
    }

    #[test]
    fn a_glob_matches_the_shape_of_a_create_path() {
        let ports = "src/features/progress/ports/*.txt";
        assert!(could_be_the_same_place(
            ports,
            "src/features/{= feature|snake =}/ports/{= port|snake =}.txt"
        ));
        assert!(!could_be_the_same_place(
            ports,
            "src/features/{= feature|snake =}/domain/{= model|snake =}.txt"
        ));
        assert!(!could_be_the_same_place(
            ports,
            "src/features/x/ports/a/b.txt"
        ));
        assert!(could_be_the_same_place("src/**", "src/a/{= b =}.txt"));
    }

    #[test]
    fn a_name_must_fit_the_globs_name() {
        assert!(could_be_the_same_name("*.txt", "{= model =}_repo.txt"));
        assert!(could_be_the_same_name("*.txt", "mod.txt"));
        assert!(!could_be_the_same_name("*.txt", "{= page =}.page"));
        assert!(could_be_the_same_name("progress", "{= feature =}"));
        assert!(!could_be_the_same_name("progress", "{= feature =}_test"));
        assert!(!could_be_the_same_name("ports", "domain"));
    }

    #[test]
    fn a_path_filled_whole_must_match_the_glob_and_not_be_left_out() {
        let ports = ports_query();
        assert!(!could_land_there(
            &ports,
            "src/features/progress/ports/mod.txt"
        ));
        assert!(could_land_there(
            &ports,
            "src/features/progress/ports/clock.txt"
        ));
        assert!(!could_land_there(
            &ports,
            "src/features/workouts/ports/clock.txt"
        ));
    }
}
