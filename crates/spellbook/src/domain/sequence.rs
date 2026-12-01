//! A sequence: the steps a pack takes a root through, in order, each a generator with a test
//! that says when it is done and, when the pack names one, a command that checks it. A file
//! under `.sorcerer/spellbook/sequences/`, read strictly: every mistake is named with its key.
//!
//! ```toml
//! name    = "Aggregate"
//! summary = "From a domain model to pages"
//! over    = "roots"     # only "roots" is known: the aggregates model.toml finds
//! input   = "root"      # the input each step's generator takes the root by
//!
//! [[steps]]
//! name      = "Persistence"
//! generator = "persistence"
//! done      = { exists = ["src/features/{= root_feature =}/ports/{= root|snake =}_repo.rs"], holes = "none" }
//! check     = ["cargo", "test", "--lib", "features::{= root_feature =}::adapters"]
//! timeout   = 900       # seconds, required with check
//! ```
//!
//! Every template sees only the root's pairs: `root`, `root_feature`, `root_file` and
//! `root_shared` (see [`crate::domain::inputs::root_pairs`]).

use serde::Deserialize;
use sorcerer_core::domain::templates::{Piece, fill, pieces};

use crate::domain::generator::Generator;
use crate::domain::generator_problems::GeneratorProblem;
use crate::domain::inputs::{root_pair_names, root_pairs};
use sorcerer_core::domain::template_blocks::Datum;

/// Where a project keeps its sequences, relative to its root.
pub const SEQUENCES_DIR: &str = ".sorcerer/spellbook/sequences";

/// The name the root reaches a sequence's templates by.
pub const ROOT: &str = "root";

/// A sequence, loaded only through [`Sequence::read`], so its steps name generators that exist
/// and take the root, each generator once, and every template reads only the root's pairs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sequence {
    /// The file's name without `.toml`: what `spellbook steps <id>` takes.
    pub id: String,
    pub name: String,
    pub summary: String,
    pub over: Over,
    /// The input each step's generator takes the root by.
    pub input: String,
    pub steps: Vec<Step>,
}

/// What a sequence walks over. Only the roots are known now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    Roots,
}

/// One step: a generator, how to tell it is done, and the command that checks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub name: String,
    pub generator: String,
    pub done: DoneTest,
    pub check: Option<Check>,
}

/// When a step is done: these files exist, and (with `holes = "none"`) no hole is open in the
/// files it covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoneTest {
    /// Templates over the root's pairs, each a path from the project's root.
    pub exists: Vec<String>,
    pub holes: HolesRule,
    /// A `picks` input of the step's generator whose new items (offered, neither made nor left
    /// out) keep the step from done; `None` when picks do not count.
    pub picks: Option<String>,
}

/// Whether open holes keep a step from done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolesRule {
    /// Holes do not count.
    Allowed,
    /// `holes = "none"`: a step with a hole open in its files is not done.
    NoneOpen,
}

/// The command that checks a step, one argument per element (no shell), and how long it may run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// Templates over the root's pairs.
    pub args: Vec<String>,
    pub timeout_secs: u64,
}

/// What a step's templates read when the root is filled in: the root's pairs.
///
/// Example: for Workout, `root = Workout`, `root_feature = workouts`, `root_file =
/// src/features/workouts/domain/workout.rs`, `root_shared = false`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootPairs(Vec<(String, String)>);

impl RootPairs {
    /// The pairs of the root whose model (as a template reads it) is given.
    pub fn of(model: &Datum) -> RootPairs {
        RootPairs(root_pairs(ROOT, model))
    }

    /// A template filled with these pairs. The template was checked at load, so it fills; a
    /// failure gives the template back as it is.
    pub fn filled(&self, template: &str) -> String {
        let pairs: Vec<(&str, &str)> = self
            .0
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        fill(template, &pairs).unwrap_or_else(|_| template.to_string())
    }
}

impl Step {
    /// The files the step's `exists` names, for this root.
    pub fn exists_paths(&self, root: &RootPairs) -> Vec<String> {
        self.done
            .exists
            .iter()
            .map(|path| root.filled(path))
            .collect()
    }

    /// The step's check command for this root, one argument each; `None` when it declares none.
    pub fn check_args(&self, root: &RootPairs) -> Option<Vec<String>> {
        self.check
            .as_ref()
            .map(|check| check.args.iter().map(|arg| root.filled(arg)).collect())
    }
}

impl Sequence {
    /// Reads the sequence `id` from its file's text, checking it against the project's
    /// generators (as [`crate::ports::generators::Generators::all`] gives them). An error is one
    /// sentence naming the key.
    ///
    /// Example: a step with `generator = "persistance"` is refused with "[[steps]] 2
    /// (Persistence): the project has no generator `persistance`".
    pub fn read(
        id: &str,
        text: &str,
        generators: &[Result<Generator, GeneratorProblem>],
    ) -> Result<Sequence, String> {
        let file: SequenceFile =
            toml::from_str(text).map_err(|e| e.message().trim().to_string())?;
        let over = over_of(&file.over)?;
        if file.steps.is_empty() {
            return Err("a sequence has at least one [[steps]]".into());
        }
        let steps = file
            .steps
            .into_iter()
            .enumerate()
            .map(|(index, step)| {
                let place = step_place(index + 1, &step.name);
                step_of(step, &file.input, generators).map_err(|why| format!("{place}: {why}"))
            })
            .collect::<Result<Vec<Step>, String>>()?;
        each_generator_once(&steps)?;
        Ok(Sequence {
            id: id.to_string(),
            name: file.name,
            summary: file.summary,
            over,
            input: file.input,
            steps,
        })
    }
}

/// The file as written; [`Sequence::read`] checks it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SequenceFile {
    name: String,
    #[serde(default)]
    summary: String,
    over: String,
    input: String,
    #[serde(default)]
    steps: Vec<StepFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepFile {
    name: String,
    generator: String,
    done: DoneFile,
    #[serde(default)]
    check: Option<toml::Value>,
    #[serde(default)]
    timeout: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DoneFile {
    #[serde(default)]
    exists: Vec<String>,
    #[serde(default)]
    holes: Option<String>,
    #[serde(default)]
    picks: Option<String>,
}

fn over_of(word: &str) -> Result<Over, String> {
    match word {
        "roots" => Ok(Over::Roots),
        _ => Err(format!("over = \"{word}\": only \"roots\" is known")),
    }
}

/// One step checked: its generator takes the input, its done test and check read only the
/// root's pairs.
fn step_of(
    step: StepFile,
    input: &str,
    generators: &[Result<Generator, GeneratorProblem>],
) -> Result<Step, String> {
    generator_takes(generators, &step.generator, input)?;
    picks_is_an_input_of(generators, &step.generator, step.done.picks.as_deref())?;
    let done = done_of(step.done)?;
    let check = check_of(step.check, step.timeout)?;
    Ok(Step {
        name: step.name,
        generator: step.generator,
        done,
        check,
    })
}

/// The generator exists, loads and has an input named `input`.
fn generator_takes(
    generators: &[Result<Generator, GeneratorProblem>],
    id: &str,
    input: &str,
) -> Result<(), String> {
    let found = generators.iter().find(|loaded| match loaded {
        Ok(generator) => generator.id == id,
        Err(problem) => problem.generator == id,
    });
    match found {
        None => Err(format!("the project has no generator `{id}`")),
        Some(Err(problem)) => Err(format!("generator `{id}` does not load: {problem}")),
        Some(Ok(generator)) if !generator.inputs.iter().any(|(name, _)| name == input) => Err(
            format!("generator `{id}` has no input `{input}` (the sequence's input)"),
        ),
        Some(Ok(_)) => Ok(()),
    }
}

/// `done.picks`, when given, names a picks input of the step's generator.
fn picks_is_an_input_of(
    generators: &[Result<Generator, GeneratorProblem>],
    id: &str,
    picks: Option<&str>,
) -> Result<(), String> {
    let Some(picks) = picks else {
        return Ok(());
    };
    let is_picks = generators
        .iter()
        .filter_map(|loaded| loaded.as_ref().ok())
        .find(|generator| generator.id == id)
        .and_then(|generator| generator.inputs.iter().find(|(name, _)| name == picks))
        .is_some_and(|(_, input)| input.is_picks());
    match is_picks {
        true => Ok(()),
        false => Err(no_picks_input_text(picks, id)),
    }
}

fn no_picks_input_text(picks: &str, id: &str) -> String {
    format!("done.picks = \"{picks}\": generator `{id}` has no picks input of that name")
}

fn done_of(done: DoneFile) -> Result<DoneTest, String> {
    if done.exists.is_empty() {
        return Err("done.exists names at least one file".into());
    }
    for path in &done.exists {
        reads_only_root_pairs(path).map_err(|why| format!("done.exists: {why}"))?;
        stays_in_the_project(path)?;
    }
    let holes = match done.holes.as_deref() {
        None => HolesRule::Allowed,
        Some("none") => HolesRule::NoneOpen,
        Some(other) => {
            return Err(format!(
                "done.holes = \"{other}\": the only value is \"none\""
            ));
        }
    };
    Ok(DoneTest {
        exists: done.exists,
        holes,
        picks: done.picks,
    })
}

/// A path `done.exists` names is relative and never climbs out of the project: the checklist
/// reads it, and a check's fingerprint hashes it.
fn stays_in_the_project(path: &str) -> Result<(), String> {
    let climbs = path.split(['/', '\\']).any(|part| part == "..");
    let absolute = path.starts_with('/') || path.starts_with('\\') || path.get(1..2) == Some(":");
    match climbs || absolute {
        true => Err(outside_the_project_text(path)),
        false => Ok(()),
    }
}

/// The check as an array of arguments with its timeout, or no check (and then no timeout).
fn check_of(check: Option<toml::Value>, timeout: Option<u64>) -> Result<Option<Check>, String> {
    let Some(check) = check else {
        return match timeout {
            Some(_) => Err("timeout is the check's: there is no check".into()),
            None => Ok(None),
        };
    };
    let args = check_arguments(&check).ok_or_else(check_not_an_array_text)?;
    for arg in &args {
        reads_only_root_pairs(arg).map_err(|why| format!("check: {why}"))?;
    }
    let timeout_secs = timeout.ok_or_else(no_timeout_text)?;
    if timeout_secs == 0 {
        return Err("timeout is in seconds, at least 1".into());
    }
    Ok(Some(Check { args, timeout_secs }))
}

/// The check's arguments when it is an array of texts, the first not empty.
fn check_arguments(check: &toml::Value) -> Option<Vec<String>> {
    let args: Vec<String> = check
        .as_array()?
        .iter()
        .map(|arg| arg.as_str().map(str::to_string))
        .collect::<Option<_>>()?;
    args.first().filter(|program| !program.is_empty())?;
    Some(args)
}

/// A template that names only the root's pairs and fills with them.
fn reads_only_root_pairs(template: &str) -> Result<(), String> {
    let known: Vec<String> = std::iter::once(ROOT.to_string())
        .chain(root_pair_names(ROOT))
        .collect();
    for piece in pieces(template)? {
        match piece {
            Piece::Text(_) => {}
            Piece::Value { name, .. } if known.iter().any(|known| known == name) => {}
            Piece::Value { name, .. } => {
                return Err(unknown_pair_text(name, template, &known));
            }
            Piece::Hole { name, .. } => {
                return Err(format!("`{template}`: the hole {name} has no place here"));
            }
        }
    }
    let sample: Vec<(&str, &str)> = known.iter().map(|name| (name.as_str(), "Sample")).collect();
    fill(template, &sample).map(|_| ())
}

/// One generator once: it keys the record's `[checks]`.
fn each_generator_once(steps: &[Step]) -> Result<(), String> {
    for (index, step) in steps.iter().enumerate() {
        if let Some(earlier) = steps[..index]
            .iter()
            .position(|other| other.generator == step.generator)
        {
            return Err(format!(
                "{}: generator `{}` is already step {} (a generator is one step: it keys the \
                 record's [checks])",
                step_place(index + 1, &step.name),
                step.generator,
                earlier + 1
            ));
        }
    }
    Ok(())
}

// The file's sentences.

/// What a name no sequence has is told: `no sequence `stew` (spellbook steps lists them)`.
pub fn no_sequence_text(id: &str) -> String {
    format!("no sequence `{id}` (spellbook steps lists them)")
}

/// `[[steps]] 2 (Persistence)`.
fn step_place(number: usize, name: &str) -> String {
    format!("[[steps]] {number} ({name})")
}

fn unknown_pair_text(name: &str, template: &str, known: &[String]) -> String {
    format!(
        "`{name}` in `{template}` is not a name a sequence's template may use (they are: {})",
        known.join(", ")
    )
}

fn check_not_an_array_text() -> String {
    "check is the command as an array, one argument each, no shell: \
     check = [\"make\", \"test\"]"
        .into()
}

fn no_timeout_text() -> String {
    "a check needs timeout, in seconds: spellbook has no default for it".into()
}

/// A sequence that does not load: its id and why, said of its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequenceProblem {
    pub sequence: String,
    pub why: String,
}

impl std::fmt::Display for SequenceProblem {
    /// `.sorcerer/spellbook/sequences/aggregate.toml: [[steps]] 2 (Persistence): …`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{SEQUENCES_DIR}/{}.toml: {}", self.sequence, self.why)
    }
}

fn outside_the_project_text(path: &str) -> String {
    format!("done.exists: `{path}` leads out of the project: write a path from the project's root")
}
