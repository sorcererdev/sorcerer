//! Which generators could create a file that a glob looks for.

use regex::Regex;

use crate::domain::generator::{Edit, Generator};

/// The ids of the generators with a `create` path that could land where the glob looks. Both
/// are compared a folder at a time, after the generator's own derived names are written out in
/// its paths (`{= dir =}/mod.rs` becomes `src/{= service|snake =}/ports/{= port|snake =}/mod.rs`): a part with `*` in the glob, or a `{= … =}` in the
/// generator's path, matches any name, and a `**` in the glob matches the rest. It is a guess
/// from the paths' shape, not a promise that the generator makes a file the glob accepts.
///
/// Example: for `src/features/progress/ports/*.rs`, a generator creating
/// `src/features/{= feature|snake =}/ports/{= port|snake =}.rs` is one, and one creating
/// `src/features/{= feature|snake =}/domain/{= model|snake =}.rs` is not.
pub fn generators_writing_to<'a>(glob: &str, generators: &'a [Generator]) -> Vec<&'a str> {
    generators
        .iter()
        .filter(|generator| {
            generator.edits.iter().any(|edit| match edit {
                Edit::Create { path, .. } => {
                    could_be_the_same_place(glob, &with_derived_names_written_out(path, generator))
                }
                Edit::Insert { .. } => false,
            })
        })
        .map(|generator| generator.id.as_str())
        .collect()
}

/// The path with each placeholder that names a `[derive]` entry replaced by that entry's
/// template, until none is left (the derived names may use each other).
fn with_derived_names_written_out(path: &str, generator: &Generator) -> String {
    let placeholder = Regex::new(r"\{=\s*(\w+)[^=]*=\}").expect("a fixed pattern");
    (0..=generator.derive.len()).fold(path.to_string(), |path, _| {
        placeholder
            .replace_all(&path, |found: &regex::Captures| {
                let name = &found[1];
                match generator.derive.iter().find(|(derived, _)| derived == name) {
                    Some((_, template)) => template.clone(),
                    None => found[0].to_string(),
                }
            })
            .into_owned()
    })
}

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

fn could_be_the_same_name(wanted: &str, written: &str) -> bool {
    wanted == written || wanted.contains(['*', '?', '[']) || written.contains("{=")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glob_matches_the_shape_of_a_create_path() {
        let ports = "src/features/progress/ports/*.rs";
        assert!(could_be_the_same_place(
            ports,
            "src/features/{= feature|snake =}/ports/{= port|snake =}.rs"
        ));
        assert!(!could_be_the_same_place(
            ports,
            "src/features/{= feature|snake =}/domain/{= model|snake =}.rs"
        ));
        assert!(!could_be_the_same_place(
            ports,
            "src/features/x/ports/a/b.rs"
        ));
        assert!(could_be_the_same_place("src/**", "src/a/{= b =}.rs"));
    }
}
