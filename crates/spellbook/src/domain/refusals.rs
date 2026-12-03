//! The shapes a generator refuses (`[[refuse]]` in its `generator.toml`): each a condition over
//! the generator's values, walked through lists when it names loops, and the sentence to say
//! where it holds. They are the pack's: the engine only decides them, before anything is
//! planned, so a generator that cannot write a shape stops with a sentence naming the shape and
//! the way out instead of writing files that do not work.
//!
//! ```toml
//! [[refuse]]
//! for  = ["t in tables.tables"]
//! when = "t.variant"
//! say  = "{= t.address =} is a table under an enum's variant: keep it in its holder's row"
//! ```

/// One `[[refuse]]`: the loops it walks (each `item in list`, as a template's `for` writes
/// it, the later ones inside the earlier), the condition that refuses (as a template's `if`
/// writes it) and the sentence said each time it holds (a template over the values and the
/// loops' items).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub loops: Vec<String>,
    pub when: String,
    pub say: String,
}

impl Refusal {
    /// The refusal as one template: its loops around `{= if when =}say{= end =}`, so it is
    /// checked and rendered as any template is, and writes one line each time it holds.
    ///
    /// Example: `for = ["t in tables.tables"]`, `when = "t.variant"`, `say = "{= t.name =}"`
    /// is `{= for t in tables.tables =}{= if t.variant =}{= t.name =}` and a line break, then
    /// `{= end =}{= end =}`.
    pub fn template(&self) -> String {
        let opened: String = self
            .loops
            .iter()
            .map(|header| format!("{{= for {header} =}}"))
            .collect();
        let closed = "{= end =}".repeat(self.loops.len());
        let sentence = self.say.replace('\n', " ");
        format!(
            "{opened}{{= if {} =}}{sentence}\n{{= end =}}{closed}",
            self.when
        )
    }
}

/// The sentences of every refusal that holds, rendered: each line of each refusal's text once,
/// in the order the refusals and their loops give them.
///
/// Example: two tables under a variant give two sentences; the same sentence twice is said
/// once.
pub fn sentences_of(rendered: &[String]) -> Vec<String> {
    rendered
        .iter()
        .flat_map(|text| text.lines())
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .fold(Vec::new(), |said: Vec<String>, line| {
            match said.iter().any(|known| known == line) {
                true => said,
                false => said.into_iter().chain([line.to_string()]).collect(),
            }
        })
}
