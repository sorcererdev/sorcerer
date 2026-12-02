//! Spellbook's generated regions as a writer (conjure's, lackey's) is told about them: the
//! lines between `spellbook:region` and `spellbook:end` are made from files, so a writer that
//! types one in, or thinks it may not add one, goes wrong. A file whose first line says
//! `spellbook:owned` is written whole by spellbook, so a writer's edit to it is lost.

/// The words that open a region spellbook keeps, after the file's comment marker.
pub const REGION_OPENS: &str = "spellbook:region";

/// The words that open the first line of a file spellbook owns, after the comment marker.
pub const OWNED_OPENS: &str = "spellbook:owned";

/// The line a writer is given when a file it may edit is one spellbook owns.
pub const OWNED_FILE_LINE: &str = "A file whose first line says spellbook:owned is written whole by spellbook sync: do not edit it (an edit is lost); change what it is made from instead.";

/// The line a writer is given when a file it may edit holds a region.
pub const GENERATED_REGIONS_LINE: &str = "Lines inside a spellbook:region are generated from files: to add one, create the file, and saving adds its line.";

/// The line for a writer: [`OWNED_FILE_LINE`] when any of the texts is a file spellbook owns
/// (its first line says so), else [`GENERATED_REGIONS_LINE`] when any holds a spellbook region;
/// `None` otherwise.
///
/// Example: a `mod.rs` holding `// spellbook:region modules (from src/*.rs; …)` gives
/// [`GENERATED_REGIONS_LINE`]; a `workout_rows.rs` starting `// spellbook:owned by persistence.`
/// gives [`OWNED_FILE_LINE`]; a file with neither gives `None`.
pub fn generated_regions_line<'a>(
    texts: impl IntoIterator<Item = &'a str>,
) -> Option<&'static str> {
    let texts: Vec<&str> = texts.into_iter().collect();
    let owned = texts.iter().any(|text| {
        text.lines()
            .next()
            .is_some_and(|first| first.contains(OWNED_OPENS))
    });
    match owned {
        true => Some(OWNED_FILE_LINE),
        false => texts
            .iter()
            .any(|text| text.contains(REGION_OPENS))
            .then_some(GENERATED_REGIONS_LINE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_owned_file_gets_its_own_line() {
        let owned = "// spellbook:owned by stow. Edits are lost.\nfn f() {}\n";
        assert_eq!(generated_regions_line([owned]), Some(OWNED_FILE_LINE));
        let region = "// spellbook:region modules (from src/*.rs)\n// spellbook:end modules\n";
        assert_eq!(
            generated_regions_line([region]),
            Some(GENERATED_REGIONS_LINE)
        );
        assert_eq!(generated_regions_line(["fn f() {}\n"]), None);
    }
}
