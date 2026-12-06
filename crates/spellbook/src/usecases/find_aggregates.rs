//! Every aggregate of a project: each file `model.toml`'s `roots` matches (and no `exclude`
//! does) read as an aggregate, or the reason it is not one. Reading takes two passes: the first
//! finds every file's root, so the second can resolve each reference against all of them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sorcerer_core::Result;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::ports::view::CodebaseView;

use crate::domain::aggregate::{
    Aggregate, IndexedRoot, ModelRules, NotAnAggregate, RootIndex, SharedTarget, joined, root_of,
    root_sharing,
};
use crate::domain::aggregate_text::not_an_aggregate_text;
use crate::domain::file_shape::FileShape;
use crate::domain::generator::same_name;
use crate::domain::model_conventions::{FEATURE_SLOT, ModelConventions};
use crate::domain::tables::{Rows, Tables};
use crate::ports::shapes::Shapes;

/// How a root's name is written with its feature when two features share the name.
///
/// Example: `catalog::Exercise`.
pub const FEATURE_SEPARATOR: &str = "::";

/// Every file `roots` matches, each read as an aggregate or not, in path order.
#[derive(Debug, Clone)]
pub struct FoundAggregates {
    files: Vec<FileRead>,
    conventions: ModelConventions,
}

/// One matched file and what it was read as.
#[derive(Debug, Clone)]
struct FileRead {
    path: PathBuf,
    read: std::result::Result<Aggregate, NotAnAggregate>,
}

/// Why a name gives no single aggregate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameStop {
    /// No aggregate has this name.
    Unknown { name: String },
    /// Aggregates in several features have this name: each spelling names one.
    Ambiguous { spellings: Vec<String> },
}

/// One aggregate as a menu offers it: the value a generator takes, and the label shown.
///
/// Example: `{ value: "Workout", label: "workouts · Workout" }`; with `Exercise` in two
/// features, `{ value: "catalog::Exercise", label: "catalog · Exercise" }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootChoice {
    pub value: String,
    pub label: String,
}

/// Reads every aggregate of the project, from the texts the view gives (an editor's view gives
/// its unsaved buffers).
///
/// Example: in sisyphus with `workouts/domain/workout.rs` and `exercises/domain/exercise.rs`,
/// the aggregates are `Workout` and `Exercise`, and `Workout`'s reference `ExerciseId` resolves
/// to the feature `exercises`.
pub fn find_aggregates(
    view: &dyn CodebaseView,
    shapes: &dyn Shapes,
    conventions: &ModelConventions,
    tables: &Tables,
) -> Result<FoundAggregates> {
    let matched = files_under_roots(view, conventions)?;
    let shaped: Vec<ShapedFile> = matched
        .into_iter()
        .map(|(path, feature)| shaped_file(view, shapes, path, feature))
        .collect();
    let roots = RootIndex::of(
        shaped
            .iter()
            .flat_map(|file| roots_named_in(file, conventions)),
    );
    let no_rows = Rows::new();
    let is_file = |path: &Path| view.exists(path);
    let rules = ModelRules {
        conventions,
        kinds: tables.rows(&conventions.kinds.table).unwrap_or(&no_rows),
        roots: &roots,
        is_file: &is_file,
    };
    let files = shaped
        .into_iter()
        .map(|file| FileRead {
            read: file
                .shape
                .and_then(|shape| Aggregate::read(&file.path, &file.feature, &shape, &rules)),
            path: file.path,
        })
        .collect();
    Ok(FoundAggregates {
        files: one_root_name_per_feature(files),
        conventions: conventions.clone(),
    })
}

/// The roots a file holds, read or not: its root (shared or not), both of its two roots, or its
/// generic root (whether those are shared is not known). A reference to any of them is
/// resolved, so it does not read as "not written yet".
fn roots_named_in(file: &ShapedFile, conventions: &ModelConventions) -> Vec<IndexedRoot> {
    let Ok(shape) = &file.shape else {
        return Vec::new();
    };
    let indexed = |name: String, shared: SharedTarget| IndexedRoot {
        name,
        feature: file.feature.clone(),
        shared,
    };
    match root_of(&file.path, shape, conventions) {
        Ok(root) => vec![indexed(
            root.name.clone(),
            root_sharing(root, &shape.words, conventions),
        )],
        Err(NotAnAggregate::TwoRoots { names }) => names
            .into_iter()
            .map(|name| indexed(name, SharedTarget::Unknown))
            .collect(),
        Err(NotAnAggregate::Generic { name }) => vec![indexed(name, SharedTarget::Unknown)],
        Err(_) => Vec::new(),
    }
}

/// The files read, each aggregate whose root name another file of its feature also has turned
/// into a file not read: no name could choose between them.
///
/// Example: `exercises/domain/exercise.rs` and `exercises/domain/exercise_v2.rs` both holding
/// `Exercise` are each "also the root of" the other.
fn one_root_name_per_feature(files: Vec<FileRead>) -> Vec<FileRead> {
    let same_root_elsewhere = |file: &FileRead| -> Option<NotAnAggregate> {
        let aggregate = file.read.as_ref().ok()?;
        let other = files.iter().find(|other| {
            other.path != file.path
                && other.read.as_ref().is_ok_and(|found| {
                    found.name == aggregate.name && found.feature == aggregate.feature
                })
        })?;
        Some(NotAnAggregate::SameRootInFeature {
            name: aggregate.name.clone(),
            other_file: other.path.clone(),
        })
    };
    let reasons: Vec<Option<NotAnAggregate>> = files.iter().map(same_root_elsewhere).collect();
    files
        .into_iter()
        .zip(reasons)
        .map(|(file, reason)| match reason {
            Some(why) => FileRead {
                read: Err(why),
                ..file
            },
            None => file,
        })
        .collect()
}

/// A matched file, its feature, and its shape or why it has none.
struct ShapedFile {
    path: PathBuf,
    feature: String,
    shape: std::result::Result<FileShape, NotAnAggregate>,
}

/// Each project file `roots` matches and no `exclude` does, with its `{feature}`.
fn files_under_roots(
    view: &dyn CodebaseView,
    conventions: &ModelConventions,
) -> Result<Vec<(PathBuf, String)>> {
    Ok(view
        .glob("**")?
        .into_iter()
        .filter_map(|path| {
            let feature = feature_of(&path, conventions).ok()?;
            Some((path, feature))
        })
        .collect())
}

/// The feature a path is an aggregate's file in, or why it is not where aggregates live.
fn feature_of(
    path: &Path,
    conventions: &ModelConventions,
) -> std::result::Result<String, NotAnAggregate> {
    let written = forward_slashes(path);
    let Some(slots) = conventions.roots.matches(&written) else {
        return Err(NotAnAggregate::NotUnderRoots {
            roots: conventions.roots.text().to_string(),
        });
    };
    if let Some(pattern) = conventions
        .exclude
        .iter()
        .find(|pattern| pattern.matches(&written).is_some())
    {
        return Err(NotAnAggregate::Excluded {
            pattern: pattern.text().to_string(),
        });
    }
    Ok(slots.get(FEATURE_SLOT).cloned().unwrap_or_default())
}

fn shaped_file(
    view: &dyn CodebaseView,
    shapes: &dyn Shapes,
    path: PathBuf,
    feature: String,
) -> ShapedFile {
    let shape = view
        .text(&path)
        .and_then(|text| shapes.read(&path, &text))
        .map_err(|e| NotAnAggregate::Unreadable { why: e.to_string() })
        .and_then(|shape| shape.ok_or(NotAnAggregate::NoShapes));
    ShapedFile {
        path,
        feature,
        shape,
    }
}

/// Whether `roots` matches the path (relative to the project) and no `exclude` does.
///
/// Example: `src/features/workouts/domain/workout.rs` is; `src/main.rs` and a file in an
/// excluded `accounts` folder are not.
pub fn is_under_roots(conventions: &ModelConventions, path: &Path) -> bool {
    feature_of(path, conventions).is_ok()
}

/// The root a file holds: its name, and the line its type starts on (from 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootInFile {
    pub name: String,
    pub line: u32,
}

/// What one file holds, read alone (the editor asks this of the file it shows): its root's
/// name and line, or why it is not an aggregate. `None` when `roots` does not match the file or an
/// `exclude` does. A reference is not resolved here; [`find_aggregates`] does that.
///
/// Example: `src/features/workouts/domain/workout.rs` gives `Some(Ok(RootInFile { name: "Workout", line: 5 }))`; `src/main.rs`
/// gives `None`.
pub fn root_in_file(
    view: &dyn CodebaseView,
    shapes: &dyn Shapes,
    conventions: &ModelConventions,
    path: &Path,
) -> Option<std::result::Result<RootInFile, NotAnAggregate>> {
    let feature = feature_of(path, conventions).ok()?;
    let file = shaped_file(view, shapes, path.to_path_buf(), feature);
    Some(file.shape.and_then(|shape| {
        root_of(path, &shape, conventions).map(|root| RootInFile {
            name: root.name.clone(),
            line: root.line,
        })
    }))
}

/// Why a name gives no single aggregate, as one sentence.
///
/// Example: `"Exercise" is a root in catalog and exercises: write catalog::Exercise or
/// exercises::Exercise.`
pub fn name_stop_text(stop: &NameStop) -> String {
    match stop {
        NameStop::Unknown { name } => {
            format!("no aggregate is named \"{name}\" (spellbook model lists them)")
        }
        NameStop::Ambiguous { spellings } => {
            let (features, names): (Vec<String>, Vec<String>) = spellings
                .iter()
                .filter_map(|spelling| spelling.split_once(FEATURE_SEPARATOR))
                .map(|(feature, name)| (feature.to_string(), name.to_string()))
                .unzip();
            let name = names.first().cloned().unwrap_or_default();
            format!(
                "\"{name}\" is a root in {}: write {}.",
                joined(&features, "and"),
                joined(spellings, "or")
            )
        }
    }
}

impl FoundAggregates {
    /// Every aggregate read, in path order.
    pub fn aggregates(&self) -> Vec<&Aggregate> {
        self.files
            .iter()
            .filter_map(|file| file.read.as_ref().ok())
            .collect()
    }

    /// The aggregate with this name: a bare root name, or `feature::Name` when two features
    /// share it. Names compare as every other enum's do, by their snake form, so `workout` is
    /// `Workout`.
    ///
    /// Example: with `Exercise` in `catalog` and `exercises`, `named("Exercise")` stops with the
    /// spellings `catalog::Exercise` and `exercises::Exercise`, and `named("catalog::Exercise")`
    /// is the first.
    pub fn named(&self, name: &str) -> std::result::Result<&Aggregate, NameStop> {
        let (feature, bare) = match name.split_once(FEATURE_SEPARATOR) {
            Some((feature, bare)) => (Some(feature), bare),
            None => (None, name),
        };
        let matching: Vec<&Aggregate> = self
            .aggregates()
            .into_iter()
            .filter(|found| same_name(&found.name, bare))
            .filter(|found| feature.is_none_or(|feature| same_name(&found.feature, feature)))
            .collect();
        match matching.as_slice() {
            [one] => Ok(one),
            [] => Err(NameStop::Unknown {
                name: name.to_string(),
            }),
            several => Err(NameStop::Ambiguous {
                spellings: several
                    .iter()
                    .map(|found| spelled_with_feature(found))
                    .collect(),
            }),
        }
    }

    /// The aggregate of the file at this path, or why the file is not one.
    ///
    /// Example: `src/main.rs` is `NotUnderRoots`; a file in an excluded folder is `Excluded`.
    pub fn at_path(&self, path: &Path) -> std::result::Result<&Aggregate, NotAnAggregate> {
        match self.files.iter().find(|file| file.path == path) {
            Some(file) => file.read.as_ref().map_err(Clone::clone),
            None => Err(feature_of(path, &self.conventions)
                .err()
                .unwrap_or_else(|| NotAnAggregate::Unreadable {
                    why: "the project has no such file".into(),
                })),
        }
    }

    /// Every aggregate as a menu offers it, by feature then name. A name two features share is
    /// written with its feature.
    pub fn choices(&self) -> Vec<RootChoice> {
        let mut named: Vec<(&Aggregate, String)> = self
            .aggregates()
            .into_iter()
            .zip(self.menu_values())
            .collect();
        named.sort_by(|(a, _), (b, _)| (&a.feature, &a.name).cmp(&(&b.feature, &b.name)));
        named
            .into_iter()
            .map(|(found, value)| RootChoice {
                value,
                label: format!("{} · {}", found.feature, found.name),
            })
            .collect()
    }

    /// The value a root input takes for each aggregate, in the order of [`Self::aggregates`]:
    /// its name, or `feature::Name` when two features share the name. Worked out in one pass
    /// over the aggregates, so a project of hundreds of roots names them all at once.
    ///
    /// Example: with `Exercise` in `catalog` and `exercises` and `Workout` in `workouts`:
    /// `catalog::Exercise`, `exercises::Exercise`, `Workout`.
    pub fn menu_values(&self) -> Vec<String> {
        let aggregates = self.aggregates();
        let mut features_by_name: HashMap<&str, usize> = HashMap::new();
        for found in &aggregates {
            *features_by_name.entry(found.name.as_str()).or_default() += 1;
        }
        aggregates
            .iter()
            .map(|found| match features_by_name[found.name.as_str()] > 1 {
                true => spelled_with_feature(found),
                false => found.name.clone(),
            })
            .collect()
    }

    /// The menu's choice for the aggregate whose file is at this path (relative to the root):
    /// what a root input takes from the file the editor shows. `None` when the file is not an
    /// aggregate's.
    ///
    /// Example: `src/features/workouts/domain/workout.rs` gives the choice `Workout`.
    pub fn choice_in_file(&self, here: &Path) -> Option<RootChoice> {
        let aggregate = self.at_path(here).ok()?;
        self.choices().into_iter().find(|choice| {
            self.named(&choice.value)
                .is_ok_and(|found| std::ptr::eq(found, aggregate))
        })
    }

    /// Why a name gives no single aggregate, as one sentence: the file holding a root of that
    /// name and why it is not read, when one does; else the stop's own sentence.
    ///
    /// Example: with `plan.rs` holding two roots, `Plan` gives the file and "holds two roots";
    /// `Nope` gives `no aggregate is named "Nope" (spellbook model lists them)`.
    pub fn name_stop_sentence(&self, name: &str, stop: &NameStop) -> String {
        match stop {
            NameStop::Unknown { .. } => self
                .why_root_is_not_read(name)
                .unwrap_or_else(|| name_stop_text(stop)),
            NameStop::Ambiguous { .. } => name_stop_text(stop),
        }
    }

    /// Why no aggregate is named so though a file holds a root of that name: the file and its
    /// reason, as one sentence. `None` when no file holds such a root.
    ///
    /// Example: with `plan.rs` holding `Plan` and `Routine`, `Plan` gives
    /// `src/features/plans/domain/plan.rs: holds two roots, Plan and Routine: keep one aggregate
    /// per file`.
    pub fn why_root_is_not_read(&self, name: &str) -> Option<String> {
        let bare = bare_root_name(name);
        let holds_it = |why: &NotAnAggregate| match why {
            NotAnAggregate::TwoRoots { names } => names.iter().any(|root| same_name(root, bare)),
            NotAnAggregate::Generic { name } => same_name(name, bare),
            NotAnAggregate::SameRootInFeature { name, .. } => same_name(name, bare),
            _ => false,
        };
        self.not_aggregates()
            .into_iter()
            .find(|(_, why)| holds_it(why))
            .map(|(path, why)| file_not_read_text(path, why))
    }

    /// Each matched file that is not an aggregate, with why, in path order.
    pub fn not_aggregates(&self) -> Vec<(&Path, &NotAnAggregate)> {
        self.files
            .iter()
            .filter_map(|file| Some((file.path.as_path(), file.read.as_ref().err()?)))
            .collect()
    }
}

/// `src/features/plans/domain/plan.rs: holds two roots, Plan and Routine: keep one aggregate per
/// file`.
fn file_not_read_text(path: &Path, why: &NotAnAggregate) -> String {
    format!("{}: {}", forward_slashes(path), not_an_aggregate_text(why))
}

/// A root's menu value without the feature it may be spelled with.
///
/// Example: `catalog::Exercise` gives `Exercise`; `Workout` gives `Workout`.
pub fn bare_root_name(value: &str) -> &str {
    value
        .split_once(FEATURE_SEPARATOR)
        .map_or(value, |(_, bare)| bare)
}

fn spelled_with_feature(found: &Aggregate) -> String {
    format!("{}{FEATURE_SEPARATOR}{}", found.feature, found.name)
}
